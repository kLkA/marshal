package setup

import (
	"context"
	"errors"
	"fmt"
	"os"
	"slices"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/extension"
)

// Check is one line of the report of the doctor.
type Check struct {
	Name   string `json:"name"`
	OK     bool   `json:"ok"`
	Detail string `json:"detail"`
	// Next is the step to do. It is empty when OK is true.
	Next string `json:"next,omitempty"`
}

const runInstall = "run: marshal install"

// Doctor checks the way from the program to the browser, in the order of the installation.
func Doctor(ctx context.Context, p Paths, transport marshal.Transport) []Check {
	checks := []Check{checkExtension(p)}
	checks = append(checks, checkBrowsers(p)...)
	return append(checks, checkProfiles(ctx, p, transport)...)
}

func checkExtension(p Paths) Check {
	check := Check{Name: "extension files", Detail: p.ExtensionDir()}
	current, err := extension.Current(p.ExtensionDir())
	switch _, statErr := os.Stat(p.ExtensionDir()); {
	case err != nil:
		check.Detail, check.Next = err.Error(), runInstall
	case errors.Is(statErr, os.ErrNotExist):
		check.Detail, check.Next = "missing: "+p.ExtensionDir(), runInstall
	case !current:
		check.Detail, check.Next = "of another version: "+p.ExtensionDir(), runInstall+", then "+reloadStep
	default:
		check.OK = true
	}
	return check
}

// NewIDStep ends the state in which two profiles have one id.
const NewIDStep = "in the copied profile open chrome://extensions, then Details and Extension options of marshal, and click \"Make a new id\""

const reloadStep = "click the reload button of marshal in chrome://extensions"

func checkBrowsers(p Paths) []Check {
	used, err := choose(p, nil)
	if err != nil {
		return []Check{{Name: "browser", Detail: err.Error(), Next: "start a supported browser once"}}
	}
	checks := make([]Check, 0, len(used))
	for _, b := range used {
		check := Check{Name: "registered in " + b.name, Next: runInstall}
		// The browser reads only the first folder of the list.
		path := b.manifests(p)[0]
		binary, err := registered(path)
		switch {
		case err != nil:
			check.Detail = err.Error()
		case binary == "":
			check.Detail = "missing or not valid: " + path
		case p.belongsToOther(binary):
			check.Detail = fmt.Sprintf("%s names another program: %s", path, binary)
			check.Next = "use that program, or run: marshal install --force"
		case binary != p.Binary:
			check.Detail = fmt.Sprintf("%s names a program that is gone: %s", path, binary)
		default:
			check.OK, check.Detail, check.Next = true, path, ""
		}
		checks = append(checks, check)
	}
	return checks
}

func checkProfiles(ctx context.Context, p Paths, transport marshal.Transport) []Check {
	const name = "connected profile"
	profiles, err := marshal.Profiles(ctx, transport)
	if err != nil {
		return []Check{{Name: name, Detail: err.Error(), Next: "follow the message"}}
	}
	if len(profiles) == 0 {
		return []Check{{Name: name, Detail: "none", Next: fmt.Sprintf(
			"start the browser, open chrome://extensions, turn on Developer mode, click \"Load unpacked\" and choose %s; when the extension is there already, click its reload button", p.ExtensionDir())}}
	}
	var checks []Check
	for _, profile := range profiles {
		if profile.SameID {
			checks = append(checks, Check{Name: name, Detail: profile.Name + ": " + profile.Problem,
				Next: NewIDStep})
			continue
		}
		check := Check{Name: name, OK: profile.Problem == "", Detail: fmt.Sprintf("%s (%s, id %s)", profile.Name, profile.Browser, profile.ID)}
		if !check.OK {
			check.Detail = profile.Name + ": " + profile.Problem
			check.Next = runInstall + ", then " + reloadStep
		}
		checks = append(checks, check)
	}
	return checks
}

// Healthy reports whether every check is OK.
func Healthy(checks []Check) bool {
	return !slices.ContainsFunc(checks, func(check Check) bool { return !check.OK })
}
