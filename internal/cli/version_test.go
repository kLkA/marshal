package cli

import (
	"bytes"
	"encoding/json"
	"runtime"
	"runtime/debug"
	"strings"
	"testing"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/extension"
)

func TestTheLineOfABuild(t *testing.T) {
	system := runtime.Version() + ", " + runtime.GOOS + "/" + runtime.GOARCH
	release := "marshal v" + extension.Version()
	info := func(version string, settings ...debug.BuildSetting) *debug.BuildInfo {
		return &debug.BuildInfo{Main: debug.Module{Version: version}, Settings: settings}
	}
	commit := debug.BuildSetting{Key: "vcs.revision", Value: "9d1721373fc7aa0011223344556677889900aabb"}
	for name, c := range map[string]struct {
		info *debug.BuildInfo
		want string
	}{
		"installed with a version":    {info("v1.2.3"), release + ", " + system},
		"installed without a release": {info("v0.0.0-20261226103652-9d1721373fc7"), release + ", commit 9d17213, " + system},
		"built from a checkout":       {info("v0.0.0-20261226103652-9d1721373fc7", commit), release + ", commit 9d17213, " + system},
		"with a change":               {info("(devel)", commit, debug.BuildSetting{Key: "vcs.modified", Value: "true"}), release + ", commit 9d17213, " + system + ", modified"},
		"without a change":            {info("(devel)", commit, debug.BuildSetting{Key: "vcs.modified", Value: "false"}), release + ", commit 9d17213, " + system},
		"no information":              {nil, release + ", " + system},
	} {
		if got := buildOf(c.info).line(); got != c.want {
			t.Errorf("%s: %q, want %q", name, got, c.want)
		}
	}
}

func TestVersion(t *testing.T) {
	var out, errs bytes.Buffer
	app := App{Build: ThisBuild(), Stdout: &out, Stderr: &errs} // no rules file and no browser
	for _, args := range []string{"version", "--version", "version --json", "--version --json"} {
		out.Reset()
		if code := app.Run(t.Context(), strings.Fields(args)); code != ExitOK || errs.Len() != 0 {
			t.Errorf("%s: exit %d, %s", args, code, &errs)
		}
		if strings.HasSuffix(args, "--json") {
			var got versionReport
			if err := json.Unmarshal(out.Bytes(), &got); err != nil || got.Build != app.Build || got.Protocol != marshal.Version {
				t.Errorf("%s: %v\n%s", args, err, &out)
			}
		} else if out.String() != app.Build.line()+"\n" {
			t.Errorf("%s: %s", args, &out)
		}
	}
	out.Reset()
	if code := app.Run(t.Context(), []string{"version", "now"}); code == ExitOK || out.Len() != 0 {
		t.Errorf("version now: exit %d, %s", code, &out)
	}
}
