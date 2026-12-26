package cli

import (
	"context"
	"flag"
	"fmt"
	"regexp"
	"runtime"
	"runtime/debug"
	"strings"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/extension"
)

// Build is the build of the program, as the command version prints it.
type Build struct {
	// Version is the release that the source belongs to. A build between two releases has the last one, and the
	// commit says which build it is.
	Version string `json:"version"`
	// Commit and Time are left out when the build does not know them, as after "go install" of a release.
	Commit   string `json:"commit,omitempty"`
	Time     string `json:"time,omitempty"`
	Modified bool   `json:"modified"`
	Go       string `json:"go"`
	OS       string `json:"os"`
	Arch     string `json:"arch"`
}

var commitVersion = regexp.MustCompile(`[-.]\d{14}-([0-9a-f]{12})$`)

// ThisBuild returns the build of the running program.
func ThisBuild() Build {
	b, _ := debug.ReadBuildInfo()
	return buildOf(b)
}

func buildOf(info *debug.BuildInfo) Build {
	b := Build{Version: "v" + extension.Version(), Go: runtime.Version(), OS: runtime.GOOS, Arch: runtime.GOARCH}
	if info == nil {
		return b
	}
	// "go install" of a commit has no other place for it than the version that Go makes.
	if made := commitVersion.FindStringSubmatch(info.Main.Version); made != nil {
		b.Commit = made[1]
	}
	for _, s := range info.Settings {
		switch s.Key {
		case "vcs.revision":
			b.Commit = s.Value
		case "vcs.time":
			b.Time = s.Value
		case "vcs.modified":
			b.Modified = s.Value == "true"
		}
	}
	return b
}

// line returns one line, such as "marshal v0.0.1, commit 9d17213, go1.27, darwin/arm64".
func (b Build) line() string {
	parts := []string{"marshal " + b.Version}
	if b.Commit != "" {
		parts = append(parts, fmt.Sprintf("commit %.7s", b.Commit))
	}
	parts = append(parts, b.Go, b.OS+"/"+b.Arch)
	if b.Modified {
		parts = append(parts, "modified")
	}
	return strings.Join(parts, ", ")
}

type versionReport struct {
	Build
	Protocol int `json:"protocol"`
}

func (a *App) version(_ context.Context, flags *flag.FlagSet, args []string) error {
	asJSON := jsonFlag(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	if *asJSON {
		return writeJSON(a.Stdout, versionReport{a.Build, marshal.Version})
	}
	_, err := fmt.Fprintln(a.Stdout, a.Build.line())
	return err
}
