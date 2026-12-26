// Package host is the native messaging host: it passes requests from a unix socket to the extension
// and the answers back.
package host

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"strconv"
	"sync"
	"sync/atomic"
	"time"

	"github.com/klka/marshal"
)

const (
	requestTimeout = 30 * time.Second
	lineEnd        = '\n'
)

// Bridge matches the answers of the extension with the requests from the socket.
type Bridge struct {
	out     io.Writer
	writeMu sync.Mutex

	mu       sync.Mutex
	pending  map[string]chan marshal.Response
	requests atomic.Uint64
	// sameID is true while another host serves a profile with the same id.
	sameID atomic.Bool
}

// NewBridge writes the requests to out.
func NewBridge(out io.Writer) *Bridge {
	return &Bridge{out: out, pending: map[string]chan marshal.Response{}}
}

// ReadLoop passes the answers on until the input ends.
func (b *Bridge) ReadLoop(in io.Reader) error {
	for {
		frame, err := ReadFrame(in)
		if err != nil {
			return err
		}
		var response marshal.Response
		if err := json.Unmarshal(frame, &response); err != nil {
			continue
		}
		if waiter, found := b.take(response.ID); found {
			waiter <- response
		}
	}
}

// Serve answers one request on each connection.
func (b *Bridge) Serve(listener net.Listener) error {
	for {
		conn, err := listener.Accept()
		if err != nil {
			return err
		}
		go b.handle(conn)
	}
}

func (b *Bridge) handle(conn net.Conn) {
	defer conn.Close()
	_ = conn.SetReadDeadline(time.Now().Add(requestTimeout))
	line, err := bufio.NewReader(io.LimitReader(conn, maxRequestLine)).ReadBytes(lineEnd)
	if errors.Is(err, io.EOF) && len(line) == maxRequestLine {
		writeAnswer(conn, failure("", marshal.CodeTooLarge, marshal.ErrTooLarge.Error()))
		return
	}
	if err != nil {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), requestTimeout)
	defer cancel()
	writeAnswer(conn, b.answer(ctx, bytes.TrimSpace(line)))
}

func writeAnswer(conn net.Conn, answer []byte) {
	_ = conn.SetWriteDeadline(time.Now().Add(requestTimeout))
	_, _ = conn.Write(append(answer, lineEnd))
}

func (b *Bridge) answer(ctx context.Context, line []byte) []byte {
	var request marshal.Request
	if err := json.Unmarshal(line, &request); err != nil {
		return failure("", marshal.CodeBadRequest, err.Error())
	}
	var response marshal.Response
	switch request.Op {
	case marshal.OpHello:
		response = b.helloResponse(ctx)
	case marshal.OpState, marshal.OpApply:
		response = b.roundTrip(ctx, request.Op, request.Args)
	default:
		return failure(request.ID, marshal.CodeUnknownOp, "unknown op: "+request.Op)
	}
	response.ID = request.ID
	answer, err := json.Marshal(response)
	if err != nil {
		return failure(request.ID, marshal.CodeFailed, err.Error())
	}
	return answer
}

func failure(id, code, message string) []byte {
	answer, _ := json.Marshal(marshal.Response{ID: id, Code: code, Error: message})
	return answer
}

func (b *Bridge) helloResponse(ctx context.Context) marshal.Response {
	hello, err := b.hello(ctx)
	if err != nil {
		if failed, ok := errors.AsType[marshal.RequestError](err); ok {
			return marshal.Response{Code: failed.Code, Error: failed.Message}
		}
		return marshal.Response{Code: marshal.CodeFailed, Error: err.Error()}
	}
	result, _ := json.Marshal(hello)
	return marshal.Response{OK: true, Result: result}
}

// hello asks the extension who it is and adds what the host knows.
func (b *Bridge) hello(ctx context.Context) (marshal.Hello, error) {
	response := b.roundTrip(ctx, marshal.OpHello, nil)
	if !response.OK {
		if response.Code == "" {
			// An extension without codes does not know hello. The command must still be able to name the problem.
			return marshal.Hello{Protocol: 0, Instance: unknownInstance, HostProtocol: marshal.Version}, nil
		}
		return marshal.Hello{}, marshal.RequestError{Code: response.Code, Message: response.Error}
	}
	var hello marshal.Hello
	if err := json.Unmarshal(response.Result, &hello); err != nil {
		return marshal.Hello{}, err
	}
	hello.HostProtocol = marshal.Version
	hello.SameID = b.sameID.Load()
	return hello, nil
}

// roundTrip sends a request under an id of its own: two programs can use the same one.
func (b *Bridge) roundTrip(ctx context.Context, op string, args json.RawMessage) marshal.Response {
	id := strconv.FormatUint(b.requests.Add(1), 10)
	request, err := json.Marshal(marshal.Request{ID: id, Op: op, Args: args})
	if err != nil {
		return marshal.Response{Code: marshal.CodeBadRequest, Error: err.Error()}
	}
	waiter := make(chan marshal.Response, 1)
	b.mu.Lock()
	b.pending[id] = waiter
	b.mu.Unlock()
	defer b.take(id)

	b.writeMu.Lock()
	err = WriteFrame(b.out, request)
	b.writeMu.Unlock()
	if errors.Is(err, marshal.ErrTooLarge) {
		return marshal.Response{Code: marshal.CodeTooLarge, Error: err.Error()}
	}
	if err != nil {
		return marshal.Response{Code: marshal.CodeFailed, Error: err.Error()}
	}
	select {
	case response := <-waiter:
		return response
	case <-ctx.Done():
		return marshal.Response{Code: marshal.CodeTimedOut, Error: marshal.ErrTimedOut.Error()}
	}
}

func (b *Bridge) take(id string) (chan marshal.Response, bool) {
	b.mu.Lock()
	defer b.mu.Unlock()
	waiter, found := b.pending[id]
	delete(b.pending, id)
	return waiter, found
}
