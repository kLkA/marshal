package host

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"strings"
	"sync"
	"sync/atomic"
	"testing"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
)

// extension answers the frames of a host with answer until the host ends.
func extension(in io.Reader, out io.Writer, answer func(marshal.Request) marshal.Response) {
	for {
		frame, err := ReadFrame(in)
		if err != nil {
			return
		}
		var request marshal.Request
		_ = json.Unmarshal(frame, &request)
		payload, _ := json.Marshal(answer(request))
		if WriteFrame(out, payload) != nil {
			return
		}
	}
}

func testPath(t *testing.T, sockets marshal.Sockets, id string) string {
	t.Helper()
	path, err := sockets.SocketPath(id)
	if err != nil {
		t.Fatal(err)
	}
	return path
}

// startBridgeParallel answers every request in its own goroutine, as the extension does.
func startBridgeParallel(t *testing.T, answer func(marshal.Request) marshal.Response) marshal.Sockets {
	t.Helper()
	return startBridgeWith(t, func(in io.Reader, out io.Writer) {
		var writing sync.Mutex
		for {
			frame, err := ReadFrame(in)
			if err != nil {
				return
			}
			go func() {
				var request marshal.Request
				_ = json.Unmarshal(frame, &request)
				payload, _ := json.Marshal(answer(request))
				writing.Lock()
				defer writing.Unlock()
				_ = WriteFrame(out, payload)
			}()
		}
	})
}

func startBridge(t *testing.T, answer func(marshal.Request) marshal.Response) marshal.Sockets {
	t.Helper()
	return startBridgeWith(t, func(in io.Reader, out io.Writer) { extension(in, out, answer) })
}

func startBridgeWith(t *testing.T, side func(io.Reader, io.Writer)) marshal.Sockets {
	t.Helper()
	extensionIn, hostOut := io.Pipe()
	hostIn, extensionOut := io.Pipe()
	bridge := NewBridge(hostOut)
	go func() { _ = bridge.ReadLoop(hostIn) }()
	go side(extensionIn, extensionOut)

	sockets := testSockets(t)
	if err := prepareDir(sockets.Dir); err != nil {
		t.Fatal(err)
	}
	listener, err := net.Listen("unix", testPath(t, sockets, "test"))
	if err != nil {
		t.Fatal(err)
	}
	go func() { _ = bridge.Serve(listener) }()
	t.Cleanup(func() {
		_ = listener.Close()
		_ = hostOut.Close()
		_ = extensionOut.Close()
	})
	return sockets
}

func connect(t *testing.T, sockets marshal.Sockets) *marshal.Client {
	t.Helper()
	client, err := marshal.Connect(context.Background(), sockets, "")
	if err != nil {
		t.Fatal(err)
	}
	return client
}

func TestBridgeForwardsRequestsAndErrors(t *testing.T) {
	browser := browsertest.New("aaaa", marshal.State{Tabs: []marshal.Tab{{ID: 3, WindowID: 1, GroupID: -1, URL: "https://example.com"}}})
	client := connect(t, startBridge(t, browser.Answer))

	state, err := client.State(context.Background())
	if err != nil || len(state.Tabs) != 1 || state.Tabs[0].URL != "https://example.com" {
		t.Errorf("got %+v, %v", state, err)
	}
	_, err = client.Apply(context.Background(), []marshal.Step{marshal.CloseStep([]int{9})})
	if err == nil || !strings.Contains(err.Error(), "No tab with id: 9") {
		t.Errorf("got %v", err)
	}
}

func TestBridgeAnswersWhenRequestIsTooLarge(t *testing.T) {
	sockets := startBridge(t, browsertest.New("aaaa", marshal.State{}).Answer)
	client := connect(t, sockets)
	huge := strings.Repeat("x", marshal.MaxRequest)
	if _, err := client.Apply(context.Background(), []marshal.Step{marshal.OpenStep(1, marshal.NoGroup, huge, "", "")}); !errors.Is(err, marshal.ErrTooLarge) {
		t.Errorf("got %v", err)
	}
	// Another program can send a line that this package does not check.
	if answer := send(t, sockets, `{"id":"`+huge+`"}`+"\n"); !strings.Contains(answer, marshal.ErrTooLarge.Error()) {
		t.Errorf("got %q", answer)
	}
	if _, err := client.Apply(context.Background(), nil); err != nil {
		t.Errorf("the host must still answer after a rejected request: %v", err)
	}
}

// send writes a line to the socket and returns the answer.
func send(t *testing.T, sockets marshal.Sockets, line string) string {
	t.Helper()
	conn, err := net.Dial("unix", testPath(t, sockets, "test"))
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close()
	go func() { _, _ = conn.Write([]byte(line)) }()
	answer, _ := bufio.NewReader(conn).ReadString('\n')
	return answer
}

func TestBridgeRefusesBadRequests(t *testing.T) {
	sockets := startBridge(t, browsertest.New("aaaa", marshal.State{}).Answer)
	for line, code := range map[string]string{
		"not json":                    marshal.CodeBadRequest,
		`{"id":"1","op":"new_id"}`:    marshal.CodeUnknownOp,
		`{"id":"1","op":"something"}`: marshal.CodeUnknownOp,
	} {
		answer := send(t, sockets, line+"\n")
		var response marshal.Response
		if err := json.Unmarshal([]byte(answer), &response); err != nil || response.OK || response.Code != code {
			t.Errorf("%q: got %q, want the code %s", line, answer, code)
		}
	}
}

// Two programs can use one id. Each gets the answer to its own request.
func TestBridgeWithTwoRequestsOfOneID(t *testing.T) {
	both := make(chan struct{})
	var arrived atomic.Int32
	sockets := startBridgeParallel(t, func(request marshal.Request) marshal.Response {
		if arrived.Add(1) == 2 {
			close(both)
		}
		<-both
		result, _ := json.Marshal(string(request.Args))
		return marshal.Response{ID: request.ID, OK: true, Result: result}
	})
	answers := make(chan string, 2)
	for _, args := range []string{"1", "2"} {
		go func() {
			answers <- args + send(t, sockets, `{"id":"same","op":"state","args":`+args+"}\n")
		}()
	}
	for range 2 {
		answer := <-answers
		var response marshal.Response
		if err := json.Unmarshal([]byte(answer[1:]), &response); err != nil || response.ID != "same" || string(response.Result) != `"`+answer[:1]+`"` {
			t.Errorf("the request %s got %q", answer[:1], answer[1:])
		}
	}
}
