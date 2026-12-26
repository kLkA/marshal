// Command marshal controls the tabs of a Chrome browser. The browser starts the same program as the
// native messaging host of the extension.
package main

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/cli"
	"github.com/klka/marshal/internal/extension"
	"github.com/klka/marshal/internal/host"
	"github.com/klka/marshal/internal/setup"
)

const (
	rulesDir  = ".config/marshal"
	rulesFile = "rules.yaml"
)

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(cli.ExitFailed)
	}
}

func run() error {
	sockets, err := marshal.DefaultSockets()
	if err != nil {
		return err
	}
	if len(os.Args) > 1 && strings.HasPrefix(os.Args[1], extension.OriginPrefix) {
		return host.Run(os.Stdin, os.Stdout, sockets)
	}

	home, err := os.UserHomeDir()
	if err != nil {
		return err
	}
	configDir, err := os.UserConfigDir()
	if err != nil {
		return err
	}
	binary, err := os.Executable()
	if err != nil {
		return err
	}
	if binary, err = filepath.EvalSymlinks(binary); err != nil {
		return err
	}
	app := cli.App{
		Transport: sockets,
		Paths:     setup.Paths{OS: runtime.GOOS, ConfigDir: configDir, Binary: binary, SocketDir: sockets.Dir},
		Build:     cli.ThisBuild(),
		RulesPath: filepath.Join(home, rulesDir, rulesFile),
		Stdout:    os.Stdout,
		Stderr:    os.Stderr,
	}
	ctx, cancel := context.WithTimeout(context.Background(), cli.Timeout)
	defer cancel()
	os.Exit(app.Run(ctx, os.Args[1:]))
	return nil
}
