package cli

import (
	"context"
	"flag"
	"io"

	"github.com/klka/marshal/internal/completion"
	"github.com/klka/marshal/internal/setup"
	"github.com/klka/marshal/rules"
)

func (a *App) completion(ctx context.Context, flags *flag.FlagSet, args []string) error {
	if err := parse(flags, args, 1, 1); err != nil {
		return err
	}
	words := map[string][]string{flagColor: rules.Colors(), "browser": setup.BrowserNames()}
	var all []completion.Command
	for _, command := range commands() {
		x := completion.Command{Name: command.name, Help: command.summary}
		if command.name == flags.Name() {
			x.Words = completion.Shells
		} else {
			// The command defines its flags and stops at the word that asks for the help.
			fs := flag.NewFlagSet(command.name, flag.ContinueOnError)
			fs.SetOutput(io.Discard)
			_ = command.run(a, ctx, fs, helpWords[:1])
			x.Flags = completion.Flags(fs, words)
		}
		all = append(all, x)
	}
	script, err := completion.Script(flags.Arg(0), "marshal", []completion.Flag{{Name: "version", Help: "print the version"}}, all)
	if err != nil {
		return usageError{err.Error()}
	}
	_, err = io.WriteString(a.Stdout, script)
	return err
}
