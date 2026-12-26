package cli

import (
	"bytes"
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
	"github.com/klka/marshal/internal/setup"
)

const (
	groupRules = "groups:\n  - name: PR\n    color: blue\n    match: [\"code.example.com/*/*/pull/**\"]\n"
	keepRules  = "protected: [\"keep:\"]\n" + groupRules
)

type result struct {
	code           int
	stdout, stderr string
}

// run executes one command against these profiles. An empty rules text means no rules file.
func run(t *testing.T, transport marshal.Transport, rules string, args ...string) result {
	t.Helper()
	home := t.TempDir()
	path := filepath.Join(home, "rules.yaml")
	if rules != "" {
		if err := os.WriteFile(path, []byte(rules), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	var stdout, stderr bytes.Buffer
	app := App{
		Transport: transport, RulesPath: path, Build: Build{Version: "v0.0.0"}, Stdout: &stdout, Stderr: &stderr,
		Paths: setup.Paths{OS: "linux", ConfigDir: home, Binary: "/opt/marshal", SocketDir: filepath.Join(home, "marshal", "run")},
	}
	code := app.Run(context.Background(), args)
	return result{code, stdout.String(), stderr.String()}
}

// demo is: 1 example | 2 example#top | PR(3) | keep: reading(4 5) | 6 pinned in window 2 | 7 in window 2.
func demo() *browsertest.Browser {
	return browsertest.New("aaaa", marshal.State{
		LastWindowID: 2,
		Groups:       []marshal.Group{{ID: 10, WindowID: 1, Title: "PR", Color: "blue"}, {ID: 11, WindowID: 1, Title: "keep: reading", Color: "red"}},
		Tabs: []marshal.Tab{
			{ID: 2, WindowID: 1, Index: 1, GroupID: -1, URL: "https://example.com/x#top"},
			{ID: 1, WindowID: 1, Index: 0, GroupID: -1, URL: "https://example.com/x"},
			{ID: 3, WindowID: 1, Index: 2, GroupID: 10, URL: "https://code.example.com/a/b/pull/1"},
			{ID: 4, WindowID: 1, Index: 3, GroupID: 11, URL: "https://example.org/read"},
			{ID: 5, WindowID: 1, Index: 4, GroupID: 11, URL: "https://example.org/read"},
			{ID: 6, WindowID: 2, Index: 0, GroupID: -1, URL: "https://example.net/pinned", Pinned: true},
			{ID: 7, WindowID: 2, Index: 1, GroupID: -1, URL: "https://example.net/loose"},
		},
	})
}

func only(browser *browsertest.Browser) browsertest.Transport {
	return browsertest.Transport{"1": browser}
}

func TestChangingCommands(t *testing.T) {
	tests := []struct {
		args   []string
		steps  []marshal.Step
		stdout string
	}{
		{[]string{"close", "1", "3"}, []marshal.Step{marshal.CloseStep([]int{1, 3})}, "closed 2\n"},
		{[]string{"close", "--match", "example.com/**", "--yes"}, []marshal.Step{marshal.CloseStep([]int{1, 2})}, "closed 2\n"},
		{[]string{"close", "--match", "absent.example.com/**", "--yes"}, nil, "closed 0\n"},
		{[]string{"move", "3", "0"}, []marshal.Step{marshal.MoveTabStep(3, 0)}, "moved 1\n"},
		{[]string{"move", "3", "-1"}, []marshal.Step{marshal.MoveTabStep(3, -1)}, "moved 1\n"},
		{[]string{"unpin", "6"}, []marshal.Step{marshal.UnpinStep([]int{6})}, "unpinned 1\n"},
		{[]string{"reload", "1", "2"}, []marshal.Step{marshal.ReloadStep([]int{1, 2})}, "reloaded 2\n"},
		{[]string{"reload", "--group", "PR"}, []marshal.Step{marshal.ReloadStep([]int{3})}, "reloaded 1\n"},
		{[]string{"group", "PR", "1"}, []marshal.Step{marshal.GroupStep(1, 10, "PR", "grey", []int{1})}, "grouped 1\n"},
		{[]string{"group", "--color", "red", "NEW", "7", "1"}, []marshal.Step{marshal.GroupStep(2, -1, "NEW", "red", []int{7, 1})}, "grouped 2\n"},
		{
			[]string{"open", "--group", "PR", "https://code.example.com/a/b/pull/1#note", "https://example.com/new"},
			[]marshal.Step{marshal.ReloadStep([]int{3}), marshal.OpenStep(2, 10, "PR", "purple", "https://example.com/new")},
			"reload\t3\tPR\thttps://code.example.com/a/b/pull/1#note\nopen\t1000\tPR\thttps://example.com/new\nopened 1, reloaded 1\n",
		},
	}
	for _, test := range tests {
		t.Run(strings.Join(test.args, " "), func(t *testing.T) {
			var want [][]marshal.Step
			if test.steps != nil {
				want = [][]marshal.Step{test.steps}
			}
			browser := demo()
			got := run(t, only(browser), keepRules, test.args...)
			if got.code != ExitOK || got.stdout != test.stdout || got.stderr != "" {
				t.Errorf("got %+v, want %q", got, test.stdout)
			}
			if !reflect.DeepEqual(browser.Applied(), want) {
				t.Errorf("applied %+v, want %+v", browser.Applied(), want)
			}

			// The dry run has the same steps and changes nothing.
			browser = demo()
			args := append([]string{test.args[0], "--dry-run", "--json"}, test.args[1:]...)
			got = run(t, only(browser), keepRules, args...)
			var planned report
			if err := json.Unmarshal([]byte(got.stdout), &planned); err != nil || got.code != ExitOK {
				t.Fatalf("dry run: %v, %+v", err, got)
			}
			if !planned.DryRun || len(browser.Applied()) != 0 {
				t.Errorf("dry run: %+v, applied %+v", planned, browser.Applied())
			}
			if !reflect.DeepEqual(append([]marshal.Step{}, planned.Steps...), append([]marshal.Step{}, test.steps...)) {
				t.Errorf("dry run: steps %+v, want %+v", planned.Steps, test.steps)
			}
		})
	}
}

func TestProtectedGroupIsNotTouched(t *testing.T) {
	for _, args := range [][]string{
		{"close", "1", "4"},
		{"close", "--match", "example.org/**", "--yes"},
		{"move", "4", "0"},
		{"move", "1", "3"},
		{"reload", "5"},
		{"reload", "--group", "keep: reading"},
		{"group", "PR", "4"},
		{"group", "keep: reading", "1"},
		{"open", "--group", "keep: reading", "https://example.com/new"},
		{"open", "--group", "keep: reading", "https://example.org/read"},
	} {
		t.Run(strings.Join(args, " "), func(t *testing.T) {
			for _, dryRun := range []bool{false, true} {
				browser := demo()
				command := slices.Clone(args)
				if dryRun {
					command = slices.Insert(command, 1, "--dry-run")
				}
				got := run(t, only(browser), keepRules, command...)
				if got.code != ExitProtected || !strings.Contains(got.stderr, `"keep: reading"`) || !strings.Contains(got.stderr, "--force") {
					t.Errorf("%v: got %+v, want exit %d", command, got, ExitProtected)
				}
				if len(browser.Applied()) != 0 {
					t.Errorf("%v: applied %+v", command, browser.Applied())
				}
			}
			browser := demo()
			if got := run(t, only(browser), keepRules, slices.Insert(slices.Clone(args), 1, "--force")...); got.code != ExitOK || len(browser.Applied()) != 1 {
				t.Errorf("with --force: got %+v, applied %+v", got, browser.Applied())
			}
			relaxed := "protection: relaxed\n" + keepRules
			if got := run(t, only(demo()), relaxed, args...); got.code != ExitOK {
				t.Errorf("relaxed: got %+v", got)
			}
			if got := run(t, only(demo()), "", args...); got.code != ExitOK {
				t.Errorf("without a rules file: got %+v", got)
			}
		})
	}
}

func TestWrongRulesFileStopsEveryChange(t *testing.T) {
	for _, args := range [][]string{{"close", "1"}, {"sync"}, {"open", "--group", "X", "https://example.com"}} {
		browser := demo()
		if got := run(t, only(browser), "groups:\n  - name: PR\n", args...); got.code != ExitFailed || len(browser.Ops()) != 0 {
			t.Errorf("%v: got %+v, requests %v", args, got, browser.Ops())
		}
	}
	if got := run(t, only(demo()), "", "sync"); got.code != ExitFailed || !strings.Contains(got.stderr, "no rules file") {
		t.Errorf("sync without a file: got %+v", got)
	}
	if got := run(t, only(demo()), "", "close", "--rules", "/absent.yaml", "1"); got.code != ExitFailed {
		t.Errorf("a named file that is missing: got %+v", got)
	}
}

func TestCloseByMask(t *testing.T) {
	browser := demo()
	got := run(t, only(browser), keepRules, "close", "--match", "example.com/**")
	if got.code != ExitUsage || got.stdout != "" || !strings.Contains(got.stderr, "--yes") || len(browser.Ops()) != 0 {
		t.Errorf("without a choice: got %+v, requests %v", got, browser.Ops())
	}
	got = run(t, only(browser), keepRules, "close", "--match", "example.com/**", "--dry-run")
	want := "close\t1\t\thttps://example.com/x\nclose\t2\t\thttps://example.com/x#top\nclosed 2 (dry run)\n"
	if got.code != ExitOK || got.stdout != want || len(browser.Applied()) != 0 {
		t.Errorf("dry run: got %+v, applied %+v", got, browser.Applied())
	}
}

// Without a group the first URL makes one, in the window that had the focus last, and the others join it.
func TestOpenMakesOneGroup(t *testing.T) {
	browser := demo()
	got := run(t, only(browser), "", "open", "--group", "New", "https://example.com/1", "https://example.com/2")
	want := []marshal.Step{
		marshal.OpenStep(2, marshal.NoGroup, "New", "purple", "https://example.com/1"),
		marshal.OpenStep(2, marshal.GroupOfStep(0), "New", "purple", "https://example.com/2"),
	}
	if got.code != ExitOK || !reflect.DeepEqual(browser.Applied(), [][]marshal.Step{want}) {
		t.Errorf("got %+v, applied %+v", got, browser.Applied())
	}
}

const newReview = "https://code.example.com/a/b/pull/2"

func TestOpenByTheRules(t *testing.T) {
	twoRules := keepRules + "  - name: Docs\n    color: green\n    match: [\"docs.example.com/**\"]\n"
	tests := []struct {
		name  string
		rules string
		urls  []string
		steps []marshal.Step
	}{
		{"the group of the rule exists", twoRules, []string{newReview}, []marshal.Step{marshal.OpenStep(2, 10, "PR", "blue", newReview)}},
		{
			"each page has its own group, and a new one is made once", twoRules,
			[]string{"https://docs.example.com/1", newReview, "https://news.example.com/", "https://docs.example.com/2"},
			[]marshal.Step{
				marshal.OpenStep(2, marshal.NoGroup, "Docs", "green", "https://docs.example.com/1"),
				marshal.OpenStep(2, 10, "PR", "blue", newReview),
				marshal.OpenStep(2, marshal.NoGroup, "", "", "https://news.example.com/"),
				marshal.OpenStep(2, marshal.GroupOfStep(0), "Docs", "green", "https://docs.example.com/2"),
			},
		},
		{"no rules file", "", []string{newReview}, []marshal.Step{marshal.OpenStep(2, marshal.NoGroup, "", "", newReview)}},
		{
			"the page is open in the group of the rule", twoRules, []string{"https://code.example.com/a/b/pull/1#note"},
			[]marshal.Step{marshal.ReloadStep([]int{3})},
		},
		{
			"no rule fits, and the page is open without a group", twoRules, []string{"https://example.net/loose"},
			[]marshal.Step{marshal.OpenStep(2, marshal.NoGroup, "", "", "https://example.net/loose")},
		},
		{
			"no rule fits, and the page is open in a group", "protection: relaxed\n" + twoRules, []string{"https://example.org/read"},
			[]marshal.Step{marshal.OpenStep(2, marshal.NoGroup, "", "", "https://example.org/read")},
		},
		{
			"a rule fits, and the page is open without a group", "groups: [{name: PR, color: blue, match: [\"example.net/**\"]}]", []string{"https://example.net/loose"},
			[]marshal.Step{marshal.OpenStep(2, 10, "PR", "blue", "https://example.net/loose")},
		},
		{
			"a rule fits, and the page is open in another group", "groups: [{name: PR, color: blue, match: [\"example.org/**\"]}]", []string{"https://example.org/read"},
			[]marshal.Step{marshal.OpenStep(2, 10, "PR", "blue", "https://example.org/read")},
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			browser := demo()
			got := run(t, only(browser), test.rules, append([]string{"open"}, test.urls...)...)
			if got.code != ExitOK || !reflect.DeepEqual(browser.Applied(), [][]marshal.Step{test.steps}) {
				t.Errorf("got %+v, applied %+v, want %+v", got, browser.Applied(), test.steps)
			}
		})
	}
}

// The next sync has nothing to do for a page that open put into its group.
func TestOpenByTheRulesNeedsNoSync(t *testing.T) {
	browser := browsertest.New("aaaa", marshal.State{
		LastWindowID: 1,
		Groups:       []marshal.Group{{ID: 10, WindowID: 1, Title: "PR", Color: "blue"}},
		Tabs: []marshal.Tab{
			{ID: 1, WindowID: 1, Index: 0, GroupID: 10, URL: "https://code.example.com/a/b/pull/1"},
			{ID: 2, WindowID: 1, Index: 1, GroupID: -1, URL: "https://example.com/x"},
		},
	})
	got := run(t, only(browser), groupRules, "open", newReview, "https://news.example.com/")
	want := "open\t1000\tPR\t" + newReview + "\nopen\t1001\t\thttps://news.example.com/\nopened 2, reloaded 0\n"
	if got.stdout != want {
		t.Errorf("got %+v, want %q", got, want)
	}
	if got := run(t, only(browser), groupRules, "sync"); got.stdout != "closed 0, grouped 0, moved 0\n" {
		t.Errorf("sync after open: %+v", got)
	}
}

func TestOpenTakesTheSamePageOnce(t *testing.T) {
	browser := demo()
	got := run(t, only(browser), "", "open", "--group", "PR", "https://example.com/new", "https://example.com/new#part",
		"https://code.example.com/a/b/pull/1", "https://code.example.com/a/b/pull/1#note")
	want := []marshal.Step{marshal.OpenStep(2, 10, "PR", "purple", "https://example.com/new"), marshal.ReloadStep([]int{3})}
	if !strings.HasSuffix(got.stdout, "\nopened 1, reloaded 1\n") || !reflect.DeepEqual(browser.Applied(), [][]marshal.Step{want}) {
		t.Errorf("got %+v, applied %+v", got, browser.Applied())
	}
}

// ending is a browser that ends after some apply requests.
type ending struct {
	browsertest.Transport
	left *int
}

func (e ending) Call(ctx context.Context, address string, request marshal.Request) (marshal.Response, error) {
	if request.Op == marshal.OpApply {
		if *e.left == 0 {
			return marshal.Response{}, marshal.ErrNotConnected
		}
		*e.left--
	}
	return e.Transport.Call(ctx, address, request)
}

func TestSyncThatIsCutOffShowsWhatWasDone(t *testing.T) {
	left := 1
	got := run(t, ending{only(demo()), &left}, keepRules, "sync", "--json")
	var partial report
	if err := json.Unmarshal([]byte(got.stdout), &partial); err != nil || got.code != ExitNotConnected {
		t.Fatalf("%v: %+v", err, got)
	}
	if partial.Summary.Closed != 1 || partial.Error == nil || partial.Error.Step != len(partial.Steps) || partial.Error.Kind != "" {
		t.Errorf("got %+v, error %+v", partial, partial.Error)
	}
}

func TestFailedStepShowsWhatWasDone(t *testing.T) {
	args := []string{"open", "--group", "PR", "https://example.com/1", browsertest.RefusedURL, "https://example.com/3"}
	got := run(t, only(demo()), "", args...)
	if got.code != ExitFailed || got.stdout != "open\t1000\tPR\thttps://example.com/1\nopened 1, reloaded 0\n" ||
		!strings.Contains(got.stderr, "step 1 (open) failed: the browser refused the address; 1 steps were done") {
		t.Errorf("got %+v", got)
	}

	got = run(t, only(demo()), "", slices.Insert(args, 1, "--json")...)
	var partial report
	if err := json.Unmarshal([]byte(got.stdout), &partial); err != nil || got.code != ExitFailed {
		t.Fatalf("%v: %+v", err, got)
	}
	if partial.Error == nil || partial.Error.Step != 1 || partial.Error.Kind != "open" || partial.Summary.Opened != 1 ||
		len(partial.Tabs) != 1 || partial.Tabs[0].TabID != 1000 || len(partial.Steps) != 1 {
		t.Errorf("got %+v", partial)
	}
}

func TestSync(t *testing.T) {
	browser := demo()
	got := run(t, only(browser), keepRules, "sync", "--dry-run")
	want := "close\t2\t\thttps://example.com/x#top\nclosed 1, grouped 0, moved 3 (dry run)\n"
	if got.code != ExitOK || got.stdout != want || len(browser.Applied()) != 0 {
		t.Errorf("dry run: got %+v, applied %+v", got, browser.Applied())
	}

	got = run(t, only(browser), keepRules, "sync", "--json")
	var done report
	if err := json.Unmarshal([]byte(got.stdout), &done); err != nil {
		t.Fatal(err)
	}
	if want := (counts{Closed: 1, Moved: 3}); done.Summary != want || done.DryRun || done.Profile != (profileRef{ID: "aaaa", Name: "aaaa"}) {
		t.Errorf("got %+v", done)
	}
	if got := run(t, only(browser), keepRules, "sync"); got.stdout != "closed 0, grouped 0, moved 0\n" {
		t.Errorf("second run: got %+v", got)
	}
}

func TestSeveralProfiles(t *testing.T) {
	work, home := demo(), browsertest.New("bbbb", marshal.State{Tabs: []marshal.Tab{{ID: 9, WindowID: 1, GroupID: -1, URL: "https://example.com/home"}}})
	work.Hello.Name = "work"
	transport := browsertest.Transport{"1": work, "2": home}

	for _, args := range [][]string{{"tabs"}, {"close", "1"}, {"sync"}, {"tabs", "--profile", "absent"}} {
		got := run(t, transport, keepRules, args...)
		if got.code != ExitProfile || !strings.Contains(got.stderr, `"work"`) || !strings.Contains(got.stderr, `"bbbb"`) || !strings.Contains(got.stderr, "--profile") {
			t.Errorf("%v: got %+v", args, got)
		}
	}
	if len(work.Applied())+len(home.Applied()) != 0 {
		t.Error("a profile was changed without a choice")
	}
	if got := run(t, transport, "", "tabs", "--profile", "bbbb"); got.stdout != "9\t1\t\thttps://example.com/home\n" {
		t.Errorf("got %+v", got)
	}
	if got := run(t, transport, "", "close", "--profile", "work", "1"); got.code != ExitOK || len(work.Applied()) != 1 || len(home.Applied()) != 0 {
		t.Errorf("got %+v", got)
	}
	if got := run(t, transport, "", "profiles"); got.stdout != "bbbb\tbbbb\tGoogle Chrome\t\nwork\taaaa\tGoogle Chrome\t\n" {
		t.Errorf("got %+v", got)
	}
}

// Two running profiles with one id: which of them connected first depends on the start of the browsers, and not
// on which one is the copy. So the same command must not change one of them today and the other one tomorrow.
func TestCopiedProfileIsNeverChosenByOrder(t *testing.T) {
	const step = "Make a new id"
	first, later := demo(), demo()
	first.Hello.Name, later.Hello.Name = "work", "work"
	later.Hello.SameID = true
	transport := browsertest.Transport{"1": first, "2": later}
	for _, args := range [][]string{{"sync"}, {"sync", "--profile", "work"}, {"sync", "--profile", "aaaa"}, {"tabs"}} {
		if got := run(t, transport, keepRules, args...); got.code != ExitProfile || !strings.Contains(got.stderr, step) || got.stdout != "" {
			t.Errorf("%v: got %+v", args, got)
		}
	}
	if len(first.Applied())+len(later.Applied()) != 0 {
		t.Error("a profile was changed")
	}

	// A name that only one of them has is a clear choice.
	later.Hello.Name = "copy"
	if got := run(t, transport, keepRules, "sync", "--profile", "work"); got.code != ExitOK || len(first.Applied()) == 0 || len(later.Applied()) != 0 {
		t.Errorf("by the name of the first one: got %+v", got)
	}
	if got := run(t, transport, keepRules, "sync", "--profile", "copy"); got.code != ExitProfile || !strings.Contains(got.stderr, step) {
		t.Errorf("by the name of the later one: got %+v", got)
	}
}

func TestExitCodesOfTheConnection(t *testing.T) {
	for _, command := range []string{"tabs", "profiles"} {
		if got := run(t, browsertest.Transport{}, "", command); got.code != ExitNotConnected || !strings.Contains(got.stderr, "doctor") {
			t.Errorf("%s: got %+v", command, got)
		}
	}
	for protocol, want := range map[int]string{marshal.Version - 1: "reload button", marshal.Version + 1: "update this program"} {
		browser := demo()
		browser.Hello.Protocol = protocol
		if got := run(t, only(browser), "", "tabs"); got.code != ExitFailed || !strings.Contains(got.stderr, want) || got.stdout != "" {
			t.Errorf("protocol %d: got %+v, want %q", protocol, got, want)
		}
	}
}

func TestInvalidInput(t *testing.T) {
	for _, args := range [][]string{
		{}, {"unknown"}, {"tabs", "x"}, {"tabs", "--nope"}, {"tabs", "--match", "https://example.com"},
		{"close"}, {"close", "abc"}, {"close", "--yes", "1"}, {"close", "--match", "example.com/**", "1"}, {"close", "--match", "["}, {"close", "--match", "example.com/**"},
		{"move", "1"}, {"move", "1", "2", "3"}, {"move", "1", "-2"}, {"sync", "foo", "--dry-run"}, {"sync", "--force"},
		{"group", "PR"}, {"group", "", "3"}, {"group", "--color", "magenta", "X", "3"},
		{"reload"}, {"reload", "--group", "PR", "3"}, {"unpin"}, {"unpin", "x"},
		{"open"}, {"open", "--group", "", "https://example.com"}, {"open", "--color", "red", "https://example.com"}, {"open", "--group", "X"}, {"open", "--group", "X", "example.com"}, {"open", "--group", "X", "--color", "magenta", "https://example.com"},
		{"install", "x"}, {"install", "--browser", "safari"}, {"uninstall", "x"}, {"doctor", "x"}, {"profiles", "x"},
		{"help", "unknown"}, {"unknown", "--help"}, {"version", "x"},
	} {
		browser := demo()
		if got := run(t, only(browser), keepRules, args...); got.code != ExitUsage || got.stdout != "" || got.stderr == "" {
			t.Errorf("%v: got %+v, want exit %d", args, got, ExitUsage)
		}
		if len(browser.Applied()) != 0 {
			t.Errorf("%v: applied %+v", args, browser.Applied())
		}
	}
}

// The command line is right, and the command fails.
func TestFailures(t *testing.T) {
	for _, args := range [][]string{{"close", "99"}, {"reload", "--group", "ABSENT"}, {"install"}, {"doctor"}} {
		if got := run(t, only(demo()), keepRules, args...); got.code != ExitFailed {
			t.Errorf("%v: got %+v, want exit %d", args, got, ExitFailed)
		}
	}
}

// The numbers are a promise to scripts, and 0, 1 and 2 mean the same in most programs.
func TestExitCodes(t *testing.T) {
	if got := [...]int{ExitOK, ExitFailed, ExitUsage, ExitProtected, ExitProfile, ExitNotConnected}; got != [...]int{0, 1, 2, 3, 4, 5} {
		t.Error(got)
	}
}

// keysOf lists the keys of a JSON value with their paths, so that a change of the schema fails a test.
func keysOf(value any, prefix string, into map[string]bool) {
	switch value := value.(type) {
	case map[string]any:
		for key, inner := range value {
			into[prefix+key] = true
			keysOf(inner, prefix+key+".", into)
		}
	case []any:
		for _, inner := range value {
			keysOf(inner, prefix, into)
		}
	}
}

func TestJSONSchema(t *testing.T) {
	const tab = "active group_id id index pinned title url window_id"
	const change = "dry_run profile profile.id profile.name steps steps.group_id steps.index steps.kind steps.tab_ids steps.window_id " +
		"summary summary.closed summary.grouped summary.moved summary.opened summary.reloaded summary.unpinned " +
		"tabs tabs.action tabs.group tabs.tab_id tabs.url"
	for command, want := range map[string]string{
		"tabs --json":     tab,
		"groups --json":   "color id tabs tabs.active tabs.group_id tabs.id tabs.index tabs.pinned tabs.title tabs.url tabs.window_id title window_id",
		"profiles --json": "browser id name",
		"close --json 1":  change,
		"open --json --group X https://example.com/new": "dry_run profile profile.id profile.name steps steps.color steps.group_id steps.index steps.kind steps.title steps.url steps.window_id " +
			"summary summary.closed summary.grouped summary.moved summary.opened summary.reloaded summary.unpinned " +
			"tabs tabs.action tabs.group tabs.tab_id tabs.url",
		"install --browser chrome --json": "dry_run files files.action files.path",
		"doctor --json":                   "checks checks.detail checks.name checks.next checks.ok ok program protocol version",
	} {
		got := run(t, only(demo()), "", strings.Fields(command)...)
		var value any
		if err := json.Unmarshal([]byte(got.stdout), &value); err != nil {
			t.Errorf("%s: %v in %q", command, err, got.stdout)
			continue
		}
		keys := map[string]bool{}
		keysOf(value, "", keys)
		var names []string
		for key := range keys {
			names = append(names, key)
		}
		slices.Sort(names)
		if joined := strings.Join(names, " "); joined != want {
			t.Errorf("%s:\n got  %s\n want %s", command, joined, want)
		}
	}
	// An empty list is [] and not null.
	if got := run(t, only(demo()), "", "tabs", "--json", "--match", "absent.example.com/**"); got.stdout != "[]\n" {
		t.Errorf("got %q", got.stdout)
	}
}

func TestHelp(t *testing.T) {
	help := run(t, only(demo()), "", "--help")
	if help.code != ExitOK {
		t.Fatalf("got %+v", help)
	}
	for _, command := range commands() {
		if !strings.Contains(help.stdout, "\n  "+command.name+" ") {
			t.Errorf("the help does not list %q", command.name)
		}
		browser := demo()
		got := run(t, only(browser), "", command.name, "--help")
		if got.code != ExitOK || !strings.HasPrefix(got.stdout, "usage: marshal "+command.name) || got.stderr != "" {
			t.Errorf("%s --help: got %+v", command.name, got)
		}
		if len(browser.Ops()) != 0 {
			t.Errorf("%s --help contacted the browser", command.name)
		}
	}
}

func TestHelpInEveryPlace(t *testing.T) {
	// Each run has its own folder for the rules file.
	same := func(help string) string {
		return regexp.MustCompile(`\S*/rules\.yaml`).ReplaceAllString(help, "rules.yaml")
	}
	whole := same(run(t, only(demo()), "", "--help").stdout)
	if got := run(t, only(demo()), "", "help", "--help"); got.code != ExitOK || same(got.stdout) != whole {
		t.Errorf("help --help: got %+v", got)
	}
	for _, command := range commands() {
		want := same(run(t, only(demo()), "", command.name, "--help").stdout)
		for _, args := range [][]string{{"help", command.name}, {command.name, "-h"}, {command.name, "1", "x", "--help"}} {
			browser := demo()
			if got := run(t, only(browser), "", args...); got.code != ExitOK || same(got.stdout) != want || got.stderr != "" || len(browser.Ops()) != 0 {
				t.Errorf("%v: got %+v", args, got)
			}
		}
		if command.name != "version" && command.name != "completion" && !strings.Contains(want, "\nflags:\n  --") {
			t.Errorf("%s has no flags in its help", command.name)
		}

		// The example works on the computer of the README.
		_, example, _ := strings.Cut(want, "\nexample:\n")
		if !strings.HasPrefix(example, "  marshal "+command.name) {
			t.Errorf("%s has no example", command.name)
			continue
		}
		app, output, _ := docsComputer(t)
		if code := app.Run(t.Context(), arguments(strings.TrimSpace(example))); code != ExitOK && command.name != "doctor" {
			t.Errorf("%s: exit %d: %s", example, code, output)
		}
	}
	// After "--" it is an argument.
	if got := run(t, only(demo()), "", "group", "--", "--help", "1"); got.code != ExitOK || got.stdout != "grouped 1\n" {
		t.Errorf("a group with the title --help: got %+v", got)
	}
}
