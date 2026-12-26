package host

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"regexp"
	"strconv"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/lock"
)

const (
	socketDirMode   = 0o700
	socketMode      = 0o600
	lockRetryPeriod = time.Second
	proofTimeout    = 5 * time.Second

	// unknownInstance starts the name of the socket for an extension that cannot tell its id.
	unknownInstance = "unknown"
	// copySuffix follows the id in the name of the socket on which a copied profile is reported.
	copySuffix = "-copy"
)

// The id becomes a file name, so it has only these characters.
var instancePattern = regexp.MustCompile(`^[a-z0-9]{1,32}$`)

// Run asks the extension for the id of its profile and serves the socket of this id until the browser
// closes the connection.
func Run(in io.Reader, out io.Writer, sockets marshal.Sockets) error {
	return run(in, out, sockets, lockRetryPeriod)
}

func run(in io.Reader, out io.Writer, sockets marshal.Sockets, retry time.Duration) error {
	if err := prepareDir(sockets.Dir); err != nil {
		return err
	}
	bridge := NewBridge(out)
	ended := make(chan error, 1)
	go func() { ended <- bridge.ReadLoop(in) }()

	instance, err := askInstance(bridge, ended)
	if err != nil {
		return withoutEOF(err)
	}
	var stop func()
	if instance == unknownInstance {
		stop, err = bridge.serveFirstFree(sockets, unknownInstance)
	} else {
		stop, err = bridge.serveOwn(sockets, instance, ended, retry)
	}
	if err != nil {
		return withoutEOF(err)
	}
	defer stop()
	return withoutEOF(<-ended)
}

// serveOwn serves the socket of the id. While another host has it, there are two cases. After a reload of the
// extension the old host needs a moment to end, however long: this host waits. Or a profile folder was
// copied and both profiles run: this host then reports it on a socket of its own, and still waits. The
// extension of a host that is about to end is gone, so only an answer from it proves the second case. No time
// limit decides, because a slow computer would make it wrong.
func (b *Bridge) serveOwn(sockets marshal.Sockets, instance string, ended <-chan error, retry time.Duration) (func(), error) {
	path, err := sockets.SocketPath(instance)
	if err != nil {
		return nil, err
	}
	stopReport := func() {}
	defer func() { stopReport() }()
	// The question can take long, and the lock must be tried in the meantime.
	proof := make(chan bool, 1)
	asked := false
	for {
		stop, err := b.serve(path)
		if err != nil {
			return nil, err
		}
		if stop != nil {
			b.sameID.Store(false)
			return stop, nil
		}
		if !asked {
			asked = true
			go func() { proof <- extensionAnswers(sockets, path, instance) }()
		}
		select {
		case err := <-ended:
			return nil, err
		case alive := <-proof:
			if !alive {
				asked = false
				time.Sleep(retry)
				continue
			}
			b.sameID.Store(true)
			if stop, err := b.serveFirstFree(sockets, instance+copySuffix); err == nil {
				stopReport = stop
			}
		case <-time.After(retry):
		}
	}
}

// extensionAnswers reports whether the extension behind another host is alive and has this id.
func extensionAnswers(sockets marshal.Sockets, path, instance string) bool {
	ctx, cancel := context.WithTimeout(context.Background(), proofTimeout)
	defer cancel()
	response, err := sockets.Call(ctx, path, marshal.Request{ID: "same-id", Op: marshal.OpHello})
	var hello marshal.Hello
	return err == nil && response.OK && json.Unmarshal(response.Result, &hello) == nil && hello.Instance == instance
}

// serveFirstFree serves the socket with this name, or with the name and a number.
func (b *Bridge) serveFirstFree(sockets marshal.Sockets, name string) (func(), error) {
	for number := 1; ; number++ {
		path, err := sockets.SocketPath(name + strconv.Itoa(number))
		if err != nil {
			return nil, err
		}
		if stop, err := b.serve(path); stop != nil || err != nil {
			return stop, err
		}
	}
}

// serve answers on a socket until the returned function is called. It returns nil when another host has the
// lock of the socket.
func (b *Bridge) serve(path string) (func(), error) {
	held, err := lock.Try(path)
	if held == nil || err != nil {
		return nil, err
	}
	if err := os.Remove(path); err != nil && !errors.Is(err, os.ErrNotExist) {
		_ = held.Close()
		return nil, err
	}
	listener, err := net.Listen("unix", path)
	if err != nil {
		_ = held.Close()
		return nil, err
	}
	// The socket goes before the lock, so a host never deletes the socket of the next one.
	stop := func() {
		_ = listener.Close()
		_ = held.Close()
	}
	if err := os.Chmod(path, socketMode); err != nil {
		stop()
		return nil, err
	}
	go func() { _ = b.Serve(listener) }()
	return stop, nil
}

// prepareDir makes the folder of the sockets, which only its owner can open.
func prepareDir(dir string) error {
	if err := os.MkdirAll(dir, socketDirMode); err != nil {
		return err
	}
	info, err := os.Lstat(dir)
	if err != nil {
		return err
	}
	if !info.IsDir() {
		return fmt.Errorf("%s is not a folder", dir)
	}
	return os.Chmod(dir, socketDirMode)
}

func askInstance(bridge *Bridge, ended <-chan error) (string, error) {
	ctx, cancel := context.WithTimeout(context.Background(), requestTimeout)
	defer cancel()
	type answer struct {
		hello marshal.Hello
		err   error
	}
	answered := make(chan answer, 1)
	go func() {
		hello, err := bridge.hello(ctx)
		answered <- answer{hello, err}
	}()
	select {
	case err := <-ended:
		return "", err
	case got := <-answered:
		if got.err != nil {
			return "", got.err
		}
		if !instancePattern.MatchString(got.hello.Instance) {
			return "", fmt.Errorf("the extension gave the id %q, which is not valid", got.hello.Instance)
		}
		return got.hello.Instance, nil
	}
}

// withoutEOF drops the end of the input, which is how the browser ends a host.
func withoutEOF(err error) error {
	if errors.Is(err, io.EOF) {
		return nil
	}
	return err
}
