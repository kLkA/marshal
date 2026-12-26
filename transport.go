package marshal

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"syscall"
)

// MaxRequest is the largest request in bytes that a browser takes from a native messaging host.
const MaxRequest = 1 << 20

const (
	configDir    = "marshal"
	socketDir    = "run"
	socketSuffix = ".sock"
	othersAccess = 0o077
	maxAnswer    = 64 << 20
	// The size of sun_path without the zero at the end.
	maxSocketPath      = 103
	maxSocketPathLinux = 107
	// anyID has the length of the ids that the extension makes.
	anyID   = "0123456789abcdef"
	lineEnd = '\n'
)

// Transport carries requests to the browser profiles that run on this computer. An own transport must answer
// OpHello with a Hello whose Protocol and HostProtocol are Version, OpState with a State and OpApply with a
// Result. A failure is a Response with a code, or an error when nothing was reached.
type Transport interface {
	// Addresses lists the profiles that may be running. The form of an address belongs to the transport.
	Addresses(ctx context.Context) ([]string, error)
	// Call sends one request to the profile at the address and returns its answer. The error matches
	// ErrNotConnected when nothing serves this address, and ErrTimedOut when the answer did not come.
	Call(ctx context.Context, address string, request Request) (Response, error)
}

// Sockets is the transport of the native messaging host: one unix socket for each running profile.
type Sockets struct {
	// Dir is the folder of the sockets. Only its owner may have access to it.
	Dir string
}

// DefaultSockets returns the transport with the folder that the host uses.
func DefaultSockets() (Sockets, error) {
	dir, err := os.UserConfigDir()
	if err != nil {
		return Sockets{}, err
	}
	return Sockets{Dir: filepath.Join(dir, configDir, socketDir)}, nil
}

// SocketPath is the socket of the profile with this id. The system limits the length of such a path.
func (s Sockets) SocketPath(id string) (string, error) {
	path := filepath.Join(s.Dir, id+socketSuffix)
	limit := maxSocketPath
	if runtime.GOOS == "linux" {
		limit = maxSocketPathLinux
	}
	if len(path) > limit {
		return "", fmt.Errorf("the path of the socket has %d bytes, this system allows %d: %s; marshal needs a home folder with a shorter path", len(path), limit, path)
	}
	return path, nil
}

// Addresses returns the paths of the sockets in the folder. A folder that does not exist has none.
func (s Sockets) Addresses(context.Context) ([]string, error) {
	if _, err := s.SocketPath(anyID); err != nil {
		return nil, err
	}
	info, err := os.Lstat(s.Dir)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if !info.IsDir() || info.Mode().Perm()&othersAccess != 0 {
		return nil, fmt.Errorf("%s must be a folder that only you can open, its mode is %v; run: chmod 700 %q", s.Dir, info.Mode(), s.Dir)
	}
	entries, err := os.ReadDir(s.Dir)
	if err != nil {
		return nil, err
	}
	var paths []string
	for _, entry := range entries {
		if strings.HasSuffix(entry.Name(), socketSuffix) {
			paths = append(paths, filepath.Join(s.Dir, entry.Name()))
		}
	}
	return paths, nil
}

// Call opens a connection for the request, writes it as one line of JSON and reads one line.
func (s Sockets) Call(ctx context.Context, address string, request Request) (Response, error) {
	payload, err := json.Marshal(request)
	if err != nil {
		return Response{}, err
	}
	if len(payload) > MaxRequest {
		return Response{}, ErrTooLarge
	}
	var dialer net.Dialer
	conn, err := dialer.DialContext(ctx, "unix", address)
	if err != nil {
		return Response{}, fmt.Errorf("%w: %w", ErrNotConnected, err)
	}
	defer conn.Close()
	stop := context.AfterFunc(ctx, func() { _ = conn.Close() })
	defer stop()
	line, err := exchange(conn, append(payload, lineEnd))
	switch {
	case ctx.Err() != nil && err != nil:
		return Response{}, ErrTimedOut
	case errors.Is(err, io.EOF), errors.Is(err, syscall.EPIPE), errors.Is(err, syscall.ECONNRESET):
		return Response{}, fmt.Errorf("%w: the browser closed the connection", ErrNotConnected)
	case err != nil:
		return Response{}, err
	}
	var response Response
	if err := json.Unmarshal(line, &response); err != nil {
		return Response{}, fmt.Errorf("the answer of the browser is not valid: %w", err)
	}
	return response, nil
}

func exchange(conn net.Conn, payload []byte) ([]byte, error) {
	if _, err := conn.Write(payload); err != nil {
		return nil, err
	}
	return bufio.NewReader(io.LimitReader(conn, maxAnswer)).ReadBytes(lineEnd)
}
