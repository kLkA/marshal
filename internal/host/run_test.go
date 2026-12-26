package host

import (
	"context"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
)

// testSockets is a short folder: a unix socket path is limited to about 100 bytes.
func testSockets(t *testing.T) marshal.Sockets {
	t.Helper()
	dir, err := os.MkdirTemp("/tmp", "marshal")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })
	return marshal.Sockets{Dir: filepath.Join(dir, "run")}
}

func profile(id, title string) func(marshal.Request) marshal.Response {
	return browsertest.New(id, marshal.State{Tabs: []marshal.Tab{{ID: 1, WindowID: 1, GroupID: -1, Title: title}}}).Answer
}

const testRetry = 20 * time.Millisecond

// startHost runs a host with a fake extension. The returned function closes the connection of the browser
// and returns the error of the host.
func startHost(t *testing.T, sockets marshal.Sockets, answer func(marshal.Request) marshal.Response) func() error {
	t.Helper()
	extensionIn, hostOut := io.Pipe()
	hostIn, extensionOut := io.Pipe()
	ended := make(chan error, 1)
	go func() { ended <- run(hostIn, hostOut, sockets, testRetry) }()
	go extension(extensionIn, extensionOut, answer)
	stopped := false
	stop := func() error {
		if stopped {
			return nil
		}
		stopped = true
		_ = extensionOut.Close()
		defer extensionIn.Close()
		select {
		case err := <-ended:
			return err
		case <-time.After(5 * time.Second):
			return errors.New("the host did not end")
		}
	}
	t.Cleanup(func() { _ = stop() })
	return stop
}

// titleOf returns the title of the only tab of a profile, or an empty text when it does not answer.
func titleOf(sockets marshal.Sockets, name string) string {
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	client, err := marshal.Connect(ctx, sockets, name)
	if err != nil {
		return ""
	}
	state, err := client.State(ctx)
	if err != nil || len(state.Tabs) != 1 {
		return ""
	}
	return state.Tabs[0].Title
}

func waitForTitle(t *testing.T, sockets marshal.Sockets, name, title string) {
	t.Helper()
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(10 * time.Millisecond) {
		if titleOf(sockets, name) == title {
			return
		}
	}
	t.Fatalf("profile %q does not answer with %q", name, title)
}

func TestEachProfileHasItsOwnSocket(t *testing.T) {
	sockets := testSockets(t)
	stopFirst := startHost(t, sockets, profile("aaaa", "first"))
	startHost(t, sockets, profile("bbbb", "second"))
	waitForTitle(t, sockets, "aaaa", "first")
	waitForTitle(t, sockets, "bbbb", "second")

	if err := stopFirst(); err != nil {
		t.Error(err)
	}
	waitForTitle(t, sockets, "", "second")
	if _, err := os.Stat(testPath(t, sockets, "aaaa")); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("the socket of an ended host is still there: %v", err)
	}
}

// slowHost holds the socket like the host of an extension that was reloaded: the process still runs, for as
// long as the test wants, and its extension is gone.
func slowHost(t *testing.T, sockets marshal.Sockets, id string, toBrowser io.Writer) (end func()) {
	t.Helper()
	bridge := NewBridge(toBrowser)
	if err := prepareDir(sockets.Dir); err != nil {
		t.Fatal(err)
	}
	stop, err := bridge.serve(testPath(t, sockets, id))
	if err != nil || stop == nil {
		t.Fatal(err)
	}
	return stop
}

// closedPipe is the output of a host whose browser has closed the connection.
type closedPipe struct{}

func (closedPipe) Write([]byte) (int, error) { return 0, io.ErrClosedPipe }

// However long the old host needs after a reload, the profile keeps its id and nothing is reported as a copy.
func TestSlowOldHostDoesNotCostTheID(t *testing.T) {
	for name, toBrowser := range map[string]io.Writer{"it says that its extension is gone": closedPipe{}, "it says nothing": io.Discard} {
		t.Run(name, func(t *testing.T) {
			sockets := testSockets(t)
			end := slowHost(t, sockets, "aaaa", toBrowser)
			startHost(t, sockets, profile("aaaa", "after the reload"))
			time.Sleep(20 * testRetry)

			entries, err := os.ReadDir(sockets.Dir)
			if err != nil {
				t.Fatal(err)
			}
			for _, entry := range entries {
				if strings.Contains(entry.Name(), copySuffix) {
					t.Errorf("a slow host is taken for a copied profile: %s", entry.Name())
				}
			}
			end()
			waitForTitle(t, sockets, "aaaa", "after the reload")
		})
	}
}

func TestCopiedProfileIsReported(t *testing.T) {
	sockets := testSockets(t)
	stopFirst := startHost(t, sockets, profile("aaaa", "first"))
	waitForTitle(t, sockets, "aaaa", "first")
	startHost(t, sockets, profile("aaaa", "second"))

	var profiles []marshal.Profile
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline) && len(profiles) < 2; time.Sleep(testRetry) {
		profiles, _ = marshal.Profiles(context.Background(), sockets)
	}
	reported := 0
	for _, found := range profiles {
		if found.ID != "aaaa" {
			t.Errorf("a profile got the other id %s", found.ID)
		}
		if found.SameID && found.Problem != "" {
			reported++
		}
	}
	if len(profiles) != 2 || reported != 1 {
		t.Fatalf("got %+v, want both profiles and a problem at one of them", profiles)
	}
	// The id does not say which one is meant.
	if _, err := marshal.Connect(context.Background(), sockets, "aaaa"); !errors.As(err, &marshal.ProfileError{}) {
		t.Errorf("got %v", err)
	}

	if err := stopFirst(); err != nil {
		t.Error(err)
	}
	waitForTitle(t, sockets, "", "second")
	profiles, err := marshal.Profiles(context.Background(), sockets)
	if err != nil || len(profiles) != 1 || profiles[0].SameID {
		t.Errorf("the only profile left is still reported: %+v, %v", profiles, err)
	}
}

func TestWaitingHostEndsWithItsBrowser(t *testing.T) {
	sockets := testSockets(t)
	defer slowHost(t, sockets, "aaaa", io.Discard)()
	stop := startHost(t, sockets, profile("aaaa", "x"))
	time.Sleep(3 * testRetry)
	if err := stop(); err != nil {
		t.Error(err)
	}
}

func TestExtensionThatDoesNotKnowHello(t *testing.T) {
	sockets := testSockets(t)
	startHost(t, sockets, func(request marshal.Request) marshal.Response {
		return marshal.Response{ID: request.ID, Error: "no code"}
	})
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(10 * time.Millisecond) {
		_, err := marshal.Connect(context.Background(), sockets, "")
		if errors.Is(err, marshal.ErrNotConnected) {
			continue
		}
		var version marshal.VersionError
		if !errors.As(err, &version) || version.Part != marshal.PartExtension || version.Newer() {
			t.Errorf("got %v, want a VersionError about an older extension", err)
		}
		return
	}
	t.Fatal("the host does not answer")
}

func TestRunRefusesAnIDThatIsNotAFileName(t *testing.T) {
	sockets := testSockets(t)
	stop := startHost(t, sockets, profile("../../evil", "x"))
	time.Sleep(100 * time.Millisecond)
	if err := stop(); err == nil || !strings.Contains(err.Error(), "not valid") {
		t.Errorf("got %v", err)
	}
}

func TestRunClosesTheFolderForOthers(t *testing.T) {
	sockets := testSockets(t)
	if err := os.MkdirAll(sockets.Dir, 0o755); err != nil {
		t.Fatal(err)
	}
	startHost(t, sockets, profile("aaaa", "x"))
	waitForTitle(t, sockets, "", "x")
	for path, want := range map[string]os.FileMode{sockets.Dir: 0o700, testPath(t, sockets, "aaaa"): 0o600} {
		info, err := os.Stat(path)
		if err != nil || info.Mode().Perm() != want {
			t.Errorf("%s: mode %v, %v, want %v", path, info.Mode().Perm(), err, want)
		}
	}
}

func TestTwoUnknownExtensionsAreBothReported(t *testing.T) {
	sockets := testSockets(t)
	unknown := func(request marshal.Request) marshal.Response {
		return marshal.Response{ID: request.ID, Error: "no code"}
	}
	startHost(t, sockets, unknown)
	startHost(t, sockets, unknown)
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(10 * time.Millisecond) {
		if profiles, err := marshal.Profiles(context.Background(), sockets); err == nil && len(profiles) == 2 {
			return
		}
	}
	t.Error("the second extension is not reported")
}
