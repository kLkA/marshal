package cli

import (
	"context"
	"flag"
	"fmt"

	"github.com/klka/marshal"
	"github.com/klka/marshal/rules"
)

const (
	flagJSON    = "json"
	flagProfile = "profile"
	flagMatch   = "match"
)

func jsonFlag(flags *flag.FlagSet) *bool { return flags.Bool(flagJSON, false, "print JSON") }

func profileFlag(flags *flag.FlagSet) *string {
	return flags.String(flagProfile, "", "`name` or id of the browser profile; needed when several are connected")
}

func matchFlag(flags *flag.FlagSet, usage string) *string {
	return flags.String(flagMatch, "", usage+" whose URL fits this `mask`, for example \"docs.example.com/**\"")
}

func (a *App) state(ctx context.Context, profile string) (marshal.State, error) {
	client, err := marshal.Connect(ctx, a.Transport, profile)
	if err != nil {
		return marshal.State{}, err
	}
	return client.State(ctx)
}

func (a *App) profiles(ctx context.Context, flags *flag.FlagSet, args []string) error {
	asJSON := jsonFlag(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	profiles, err := marshal.Profiles(ctx, a.Transport)
	if err != nil {
		return err
	}
	if len(profiles) == 0 {
		return marshal.ErrNotConnected
	}
	if *asJSON {
		return writeJSON(a.Stdout, profiles)
	}
	for _, profile := range profiles {
		fmt.Fprintf(a.Stdout, "%s\t%s\t%s\t%s\n", profile.Name, profile.ID, profile.Browser, profile.Problem)
	}
	return nil
}

func (a *App) tabs(ctx context.Context, flags *flag.FlagSet, args []string) error {
	asJSON, profile := jsonFlag(flags), profileFlag(flags)
	match := matchFlag(flags, "print only the tabs")
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	fits, err := matcher(*match)
	if err != nil {
		return err
	}
	state, err := a.state(ctx, *profile)
	if err != nil {
		return err
	}
	tabs := []marshal.Tab{}
	for _, tab := range state.SortedTabs() {
		if fits(tab.URL) {
			tabs = append(tabs, tab)
		}
	}
	if *asJSON {
		return writeJSON(a.Stdout, tabs)
	}
	titles := titlesOf(state)
	for _, tab := range tabs {
		fmt.Fprintf(a.Stdout, "%d\t%d\t%s\t%s\n", tab.ID, tab.WindowID, titles[tab.GroupID], tab.URL)
	}
	return nil
}

// matcher returns a function that is true for every URL when the mask is empty.
func matcher(mask string) (func(string) bool, error) {
	if mask == "" {
		return func(string) bool { return true }, nil
	}
	parsed, err := rules.ParseMask(mask)
	if err != nil {
		return nil, usageError{err.Error()}
	}
	return parsed.Matches, nil
}

func titlesOf(state marshal.State) map[int]string {
	titles := make(map[int]string, len(state.Groups))
	for _, group := range state.Groups {
		titles[group.ID] = group.Title
	}
	return titles
}

type groupView struct {
	marshal.Group
	Tabs []marshal.Tab `json:"tabs"`
}

func (a *App) groups(ctx context.Context, flags *flag.FlagSet, args []string) error {
	asJSON, profile := jsonFlag(flags), profileFlag(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	state, err := a.state(ctx, *profile)
	if err != nil {
		return err
	}
	tabs := state.SortedTabs()
	views := make([]groupView, 0, len(state.Groups))
	for _, group := range state.Groups {
		view := groupView{Group: group, Tabs: []marshal.Tab{}}
		for _, tab := range tabs {
			if tab.GroupID == group.ID {
				view.Tabs = append(view.Tabs, tab)
			}
		}
		views = append(views, view)
	}
	if *asJSON {
		return writeJSON(a.Stdout, views)
	}
	for _, view := range views {
		fmt.Fprintf(a.Stdout, "%s\t%s\twindow %d\t%d tabs\n", view.Title, view.Color, view.WindowID, len(view.Tabs))
		for _, tab := range view.Tabs {
			fmt.Fprintf(a.Stdout, "  %d\t%s\n", tab.ID, tab.URL)
		}
	}
	return nil
}
