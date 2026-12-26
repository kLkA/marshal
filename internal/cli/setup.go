package cli

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"os"
	"slices"
	"strings"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/setup"
	"github.com/klka/marshal/rules"
)

// errUnhealthy gives the exit code of a doctor that found a problem. The report has the text.
var errUnhealthy = errors.New("a check failed")

type setupReport struct {
	DryRun bool         `json:"dry_run"`
	Files  []setup.File `json:"files"`
}

type doctorReport struct {
	OK       bool          `json:"ok"`
	Program  string        `json:"program"`
	Version  string        `json:"version"`
	Protocol int           `json:"protocol"`
	Checks   []setup.Check `json:"checks"`
}

func (a *App) install(_ context.Context, flags *flag.FlagSet, args []string) error {
	var names []string
	flags.Func("browser", "register in this `browser` only, can be repeated: "+strings.Join(setup.BrowserNames(), ", "), func(name string) error {
		names = append(names, name)
		return nil
	})
	force := flags.Bool(flagForce, false, "also replace the registration of another marshal program")
	dryRun := flags.Bool(flagDryRun, false, "print the files and write nothing")
	asJSON := jsonFlag(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	files, err := setup.Install(a.Paths, names, *force, *dryRun)
	if errors.As(err, &setup.UnknownBrowserError{}) {
		return usageError{err.Error()}
	}
	if err != nil {
		return err
	}
	if err := a.printFiles(files, *dryRun, *asJSON); err != nil || *asJSON || *dryRun {
		return err
	}
	fmt.Fprintf(a.Stdout, `
next, in each browser profile:
  first time: open chrome://extensions, turn on Developer mode, click "Load unpacked" and choose
              %s
  update:     open chrome://extensions and click the reload button of marshal
then: marshal doctor
`, a.Paths.ExtensionDir())
	return nil
}

func (a *App) uninstall(_ context.Context, flags *flag.FlagSet, args []string) error {
	dryRun := flags.Bool(flagDryRun, false, "print the files and remove nothing")
	asJSON := jsonFlag(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	files, err := setup.Uninstall(a.Paths, *dryRun)
	if err != nil {
		return err
	}
	if err := a.printFiles(files, *dryRun, *asJSON); err != nil || *asJSON || *dryRun {
		return err
	}
	fmt.Fprintln(a.Stdout, "\nnext: remove marshal in chrome://extensions, then delete this program")
	return nil
}

func (a *App) printFiles(files []setup.File, dryRun, asJSON bool) error {
	if asJSON {
		return writeJSON(a.Stdout, setupReport{DryRun: dryRun, Files: files})
	}
	for _, file := range files {
		line := file.Action + "\t" + file.Path
		if file.Note != "" {
			line += "\t" + file.Note
		}
		fmt.Fprintln(a.Stdout, line)
	}
	if dryRun {
		fmt.Fprintf(a.Stdout, "%d files or folders%s\n", len(files), dryRunSuffix)
	}
	return nil
}

func (a *App) doctor(ctx context.Context, flags *flag.FlagSet, args []string) error {
	asJSON := jsonFlag(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	checks := append(setup.Doctor(ctx, a.Paths, a.Transport), a.checkRules())
	healthy := setup.Healthy(checks)
	if *asJSON {
		if err := writeJSON(a.Stdout, doctorReport{
			OK: healthy, Program: a.Paths.Binary, Version: a.Build.Version, Protocol: marshal.Version, Checks: checks,
		}); err != nil {
			return err
		}
	} else {
		fmt.Fprintf(a.Stdout, "marshal %s, protocol %d, %s\n", a.Build.Version, marshal.Version, a.Paths.Binary)
		for _, check := range checks {
			mark := "ok     "
			if !check.OK {
				mark = "problem"
			}
			fmt.Fprintf(a.Stdout, "%s  %s: %s\n", mark, check.Name, check.Detail)
			if check.Next != "" {
				fmt.Fprintf(a.Stdout, "         next: %s\n", check.Next)
			}
		}
	}
	if !healthy {
		return errUnhealthy
	}
	return nil
}

func (a *App) checkRules() setup.Check {
	check := setup.Check{Name: "rules file", OK: true, Detail: a.RulesPath}
	cfg, err := rules.Load(a.RulesPath)
	switch {
	case errors.Is(err, os.ErrNotExist):
		check.Detail = "none at " + a.RulesPath + "; only sync needs it, and without it no group is protected"
	case err != nil:
		check.OK, check.Detail, check.Next = false, err.Error(), "correct the file"
	case len(cfg.Protected) > 0:
		quoted := slices.Clone(cfg.Protected)
		for i := range quoted {
			quoted[i] = fmt.Sprintf("%q", quoted[i])
		}
		check.Detail += ", protected: " + strings.Join(quoted, ", ")
	}
	return check
}
