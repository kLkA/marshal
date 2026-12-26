package marshal_test

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"net"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
)

func oneTab(id int) marshal.State {
	return marshal.State{Tabs: []marshal.Tab{{ID: id, WindowID: 1, GroupID: marshal.NoGroup, URL: "https://example.com"}}}
}

func twoProfiles() (browsertest.Transport, *browsertest.Browser, *browsertest.Browser) {
	work, home := browsertest.New("aaaa", oneTab(1)), browsertest.New("bbbb", oneTab(2))
	work.Hello.Name = "work"
	return browsertest.Transport{"1": work, "2": home, "ended": nil}, work, home
}

func TestConnectChoosesAProfile(t *testing.T) {
	transport, _, _ := twoProfiles()
	for name, want := range map[string]int{"work": 1, "aaaa": 1, "bbbb": 2} {
		client, err := marshal.Connect(context.Background(), transport, name)
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		if state, err := client.State(context.Background()); err != nil || state.Tabs[0].ID != want {
			t.Errorf("%s: got %+v, %v", name, state, err)
		}
	}
}

func TestConnectNeverChoosesByItself(t *testing.T) {
	transport, _, home := twoProfiles()
	for _, name := range []string{"", "other"} {
		_, err := marshal.Connect(context.Background(), transport, name)
		var several marshal.ProfileError
		if !errors.As(err, &several) || several.Name != name || len(several.Running) != 2 {
			t.Errorf("%q: got %v", name, err)
			continue
		}
		if !strings.Contains(err.Error(), `"work" (id aaaa)`) || !strings.Contains(err.Error(), `"bbbb" (id bbbb)`) {
			t.Errorf("%q: the message does not list the profiles: %v", name, err)
		}
	}
	home.Hello.Name = "work"
	if _, err := marshal.Connect(context.Background(), transport, "work"); !errors.As(err, &marshal.ProfileError{}) {
		t.Errorf("two profiles have the name: got %v", err)
	}
}

func TestConnectWithoutBrowser(t *testing.T) {
	for _, transport := range []marshal.Transport{
		browsertest.Transport{}, browsertest.Transport{"ended": nil}, marshal.Sockets{Dir: "/tmp/marshal-absent"},
	} {
		if _, err := marshal.Connect(context.Background(), transport, ""); !errors.Is(err, marshal.ErrNotConnected) {
			t.Errorf("got %v, want ErrNotConnected", err)
		}
	}
}

func TestAnotherVersionStopsEveryRequest(t *testing.T) {
	for name, test := range map[string]struct {
		extension, host int
		want            marshal.VersionError
	}{
		"old extension": {marshal.Version - 1, marshal.Version, marshal.VersionError{Part: marshal.PartExtension, Found: marshal.Version - 1}},
		"new extension": {marshal.Version + 1, marshal.Version, marshal.VersionError{Part: marshal.PartExtension, Found: marshal.Version + 1}},
		"old host":      {marshal.Version, marshal.Version - 1, marshal.VersionError{Part: marshal.PartHost, Found: marshal.Version - 1}},
	} {
		t.Run(name, func(t *testing.T) {
			browser := browsertest.New("aaaa", oneTab(1))
			browser.Hello.Protocol, browser.Hello.HostProtocol = test.extension, test.host

			_, err := marshal.Connect(context.Background(), browsertest.Transport{"1": browser}, "")

			var got marshal.VersionError
			if !errors.As(err, &got) || got != test.want {
				t.Errorf("got %v, want %v", err, test.want)
			}
			if !slices.Equal(browser.Ops(), []string{marshal.OpHello}) {
				t.Errorf("requests %v went to a part of another version", browser.Ops())
			}
			profiles, err := marshal.Profiles(context.Background(), browsertest.Transport{"1": browser})
			if err != nil || len(profiles) != 1 || profiles[0].Problem != test.want.Error() {
				t.Errorf("profiles %+v, %v", profiles, err)
			}
		})
	}
}

// socketDir returns a short folder: a unix socket path is limited to about 100 bytes.
func socketDir(t *testing.T) marshal.Sockets {
	t.Helper()
	dir, err := os.MkdirTemp("/tmp", "marshal")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })
	return marshal.Sockets{Dir: dir}
}

func socketPath(t *testing.T, sockets marshal.Sockets, id string) string {
	t.Helper()
	path, err := sockets.SocketPath(id)
	if err != nil {
		t.Fatal(err)
	}
	return path
}

// serve answers on the socket of the profile. A nil answer keeps the connection open and says nothing.
func serve(t *testing.T, sockets marshal.Sockets, id string, answer func(marshal.Request) *marshal.Response) {
	t.Helper()
	listener, err := net.Listen("unix", socketPath(t, sockets, id))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = listener.Close() })
	go func() {
		for {
			conn, err := listener.Accept()
			if err != nil {
				return
			}
			go func() {
				defer conn.Close()
				line, _ := bufio.NewReader(conn).ReadBytes('\n')
				var request marshal.Request
				_ = json.Unmarshal(line, &request)
				response := answer(request)
				if response == nil {
					_, _ = conn.Read(make([]byte, 1))
					return
				}
				payload, _ := json.Marshal(response)
				_, _ = conn.Write(append(payload, '\n'))
			}()
		}
	}()
}

func TestSocketsCarryRequests(t *testing.T) {
	sockets := socketDir(t)
	browser := browsertest.New("aaaa", oneTab(7))
	serve(t, sockets, "aaaa", func(request marshal.Request) *marshal.Response {
		response := browser.Answer(request)
		return &response
	})
	// A socket file without a process is what a crash leaves.
	if err := os.WriteFile(socketPath(t, sockets, "crashed"), nil, 0o600); err != nil {
		t.Fatal(err)
	}

	client, err := marshal.Connect(context.Background(), sockets, "")
	if err != nil {
		t.Fatal(err)
	}
	result, err := client.Apply(context.Background(), []marshal.Step{marshal.OpenStep(1, marshal.NoGroup, "News", "red", "https://example.org")})
	if err != nil || len(result.Opened) != 1 || result.Opened[0].TabID != 1000 {
		t.Errorf("got %+v, %v", result, err)
	}
	_, err = client.Apply(context.Background(), []marshal.Step{
		marshal.OpenStep(1, marshal.NoGroup, "Docs", "", "https://example.org/2"), marshal.CloseStep([]int{99}), marshal.CloseStep([]int{7}),
	})
	var failed marshal.StepError
	if !errors.As(err, &failed) {
		t.Fatalf("got %v, want a StepError", err)
	}
	if failed.Step != 1 || failed.Kind != marshal.StepClose || failed.Result.Done != 1 || len(failed.Result.Opened) != 1 || failed.Result.Opened[0].TabID != 1001 {
		t.Errorf("got %+v", failed)
	}
}

func TestSilentProfileIsNotSkipped(t *testing.T) {
	sockets := socketDir(t)
	serve(t, sockets, "silent", func(marshal.Request) *marshal.Response { return nil })
	browser := browsertest.New("aaaa", oneTab(7))
	serve(t, sockets, "aaaa", func(request marshal.Request) *marshal.Response {
		response := browser.Answer(request)
		return &response
	})
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()

	_, err := marshal.Connect(ctx, sockets, "")
	if !errors.As(err, &marshal.ProfileError{}) {
		t.Errorf("got %v, want a ProfileError with both profiles", err)
	}

	ctx, cancel = context.WithTimeout(context.Background(), 100*time.Millisecond)
	defer cancel()
	if _, err := marshal.Connect(ctx, sockets, "silent"); !errors.Is(err, marshal.ErrTimedOut) {
		t.Errorf("got %v, want ErrTimedOut", err)
	}
}

func TestSocketsRefuseAFolderThatOthersCanOpen(t *testing.T) {
	sockets := socketDir(t)
	if err := os.Chmod(sockets.Dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := marshal.Profiles(context.Background(), sockets); err == nil || !strings.Contains(err.Error(), "chmod 700") {
		t.Errorf("got %v, want the command that corrects the mode", err)
	}
	link := marshal.Sockets{Dir: filepath.Join(socketDir(t).Dir, "link")}
	if err := os.Symlink(socketDir(t).Dir, link.Dir); err != nil {
		t.Fatal(err)
	}
	if _, err := marshal.Profiles(context.Background(), link); err == nil {
		t.Error("a symbolic link was accepted")
	}
}

// The path of a unix socket is limited, and the message of the system does not say so.
func TestLongSocketPath(t *testing.T) {
	sockets := marshal.Sockets{Dir: "/tmp/" + strings.Repeat("a", 90)}
	if _, err := marshal.Connect(context.Background(), sockets, ""); err == nil || !strings.Contains(err.Error(), "shorter path") {
		t.Errorf("got %v", err)
	}
	fits := marshal.Sockets{Dir: "/tmp/" + strings.Repeat("a", 103-len("/tmp/")-len("/0123456789abcdef.sock"))}
	if path, err := fits.SocketPath("0123456789abcdef"); err != nil || len(path) != 103 {
		t.Errorf("got %q, %v", path, err)
	}
}

func TestCodesBecomeErrors(t *testing.T) {
	sockets := socketDir(t)
	code := ""
	browser := browsertest.New("aaaa", oneTab(7))
	serve(t, sockets, "aaaa", func(request marshal.Request) *marshal.Response {
		response := browser.Answer(request)
		if request.Op == marshal.OpState {
			response = marshal.Response{ID: request.ID, Code: code, Error: "any text"}
		}
		return &response
	})
	client, err := marshal.Connect(context.Background(), sockets, "")
	if err != nil {
		t.Fatal(err)
	}
	for given, want := range map[string]error{
		marshal.CodeTimedOut: marshal.ErrTimedOut,
		marshal.CodeTooLarge: marshal.ErrTooLarge,
		marshal.CodeFailed:   marshal.RequestError{Code: marshal.CodeFailed, Message: "any text"},
	} {
		code = given
		if _, err := client.State(context.Background()); !errors.Is(err, want) {
			t.Errorf("%s: got %v, want %v", given, err, want)
		}
	}
}
