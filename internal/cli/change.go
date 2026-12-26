package cli

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"net/url"
	"os"
	"slices"
	"strconv"
	"strings"

	"github.com/klka/marshal"
	"github.com/klka/marshal/rules"
)

const (
	flagGroup        = "group"
	flagColor        = "color"
	flagForce        = "force"
	flagDryRun       = "dry-run"
	defaultOpenColor = "purple"
	dryRunSuffix     = " (dry run)"
)

// The actions on a tab in the output. They are the words of the command names.
const (
	actionClose  = "close"
	actionGroup  = "group"
	actionMove   = "move"
	actionOpen   = "open"
	actionReload = "reload"
	actionUnpin  = "unpin"
)

// report is the JSON output of every command that changes tabs.
type report struct {
	DryRun  bool           `json:"dry_run"`
	Profile profileRef     `json:"profile"`
	Summary counts         `json:"summary"`
	Tabs    []tabChange    `json:"tabs"`
	Steps   []marshal.Step `json:"steps"`
	// Error is there when a step failed. Then the other fields say what was done before it.
	Error *stepFailure `json:"error,omitempty"`
}

// profileRef names the profile that was changed. The name can change and can exist twice, the id does not.
type profileRef struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}

type stepFailure struct {
	// Step is the position of the failed step. It follows the last one in the list of the steps.
	Step int `json:"step"`
	// Kind is missing when the request failed as a whole, for example when the browser was closed.
	Kind    string `json:"kind,omitempty"`
	Message string `json:"message"`
}

type counts struct {
	Closed   int `json:"closed"`
	Grouped  int `json:"grouped"`
	Moved    int `json:"moved"`
	Opened   int `json:"opened"`
	Reloaded int `json:"reloaded"`
	Unpinned int `json:"unpinned"`
}

type tabChange struct {
	Action string `json:"action"`
	// TabID is missing for a tab that a dry run would open.
	TabID int    `json:"tab_id,omitempty"`
	Group string `json:"group"`
	URL   string `json:"url"`
}

// changer is a command that changes tabs: its common flags, and after connect the browser.
type changer struct {
	app     *App
	dryRun  *bool
	asJSON  *bool
	force   *bool
	profile *string
	rules   *string

	cfg    rules.Config
	client *marshal.Client
	state  marshal.State
	// failure goes into the report.
	failure *stepFailure
}

func (a *App) newChanger(flags *flag.FlagSet) *changer {
	return &changer{
		app:     a,
		dryRun:  flags.Bool(flagDryRun, false, "print what would change and change nothing"),
		asJSON:  jsonFlag(flags),
		profile: profileFlag(flags),
		rules:   flags.String("rules", "", "read the rules from this `file`; the default is "+a.RulesPath),
		force:   new(bool),
	}
}

func (c *changer) allowForce(flags *flag.FlagSet) {
	flags.BoolVar(c.force, flagForce, false, "also change protected groups")
}

// connect loads the rules file and reads the state. Only sync needs a rules file: for the other commands
// a missing default file means that no group is protected. A wrong file stops every command.
func (c *changer) connect(ctx context.Context, needRules bool) error {
	path := *c.rules
	if path == "" {
		path = c.app.RulesPath
	}
	cfg, err := rules.Load(path)
	if err != nil && (needRules || *c.rules != "" || !errors.Is(err, os.ErrNotExist)) {
		return err
	}
	c.cfg = cfg
	if c.client, err = marshal.Connect(ctx, c.app.Transport, *c.profile); err != nil {
		return err
	}
	c.state, err = c.client.State(ctx)
	return err
}

// apply sends the steps, or only checks them in a dry run. This is the one place where the commands
// change tabs, and the guard of the protected groups stands here.
func (c *changer) apply(ctx context.Context, steps []marshal.Step) (marshal.Result, error) {
	switch {
	case len(steps) == 0:
		return marshal.Result{}, nil
	case *c.dryRun && *c.force:
		return marshal.Result{}, nil
	case *c.dryRun:
		return marshal.Result{}, c.cfg.Check(c.state, steps)
	}
	return c.browser().Apply(ctx, steps)
}

func (c *changer) browser() marshal.Browser {
	if *c.force {
		return c.client
	}
	return rules.Guard(c.client, c.cfg)
}

// changeTabs applies one step to tabs that exist and prints the result.
func (c *changer) changeTabs(ctx context.Context, action string, ids []int, group string, step marshal.Step) error {
	changes, err := c.changesFor(action, ids, group)
	if err != nil {
		return err
	}
	var steps []marshal.Step
	if len(ids) > 0 {
		steps = []marshal.Step{step}
	}
	if _, err := c.apply(ctx, steps); err != nil {
		return c.printFailure(err, counts{}, nil, nil, action)
	}
	return c.print(countChanges(changes), changes, steps, action)
}

// changesFor describes the tabs with these ids. An empty group means the group in which a tab is.
func (c *changer) changesFor(action string, ids []int, group string) ([]tabChange, error) {
	titles := titlesOf(c.state)
	changes := make([]tabChange, 0, len(ids))
	for _, id := range ids {
		at := slices.IndexFunc(c.state.Tabs, func(tab marshal.Tab) bool { return tab.ID == id })
		if at < 0 {
			return nil, fmt.Errorf("tab %d not found, run \"marshal tabs\" for the ids", id)
		}
		tab := c.state.Tabs[at]
		title := group
		if title == "" {
			title = titles[tab.GroupID]
		}
		changes = append(changes, tabChange{Action: action, TabID: id, Group: title, URL: tab.URL})
	}
	return changes, nil
}

func countChanges(changes []tabChange) counts {
	var total counts
	for _, change := range changes {
		*total.of(change.Action)++
	}
	return total
}

func (c *counts) of(action string) *int {
	switch action {
	case actionClose:
		return &c.Closed
	case actionGroup:
		return &c.Grouped
	case actionMove:
		return &c.Moved
	case actionOpen:
		return &c.Opened
	case actionReload:
		return &c.Reloaded
	default:
		return &c.Unpinned
	}
}

var pastWords = map[string]string{
	actionClose: "closed", actionGroup: "grouped", actionMove: "moved",
	actionOpen: "opened", actionReload: "reloaded", actionUnpin: "unpinned",
}

// printFailure prints what was done before a step failed, and returns the error. Another error is returned
// without a report: then nothing is known to be done.
func (c *changer) printFailure(err error, total counts, changes []tabChange, steps []marshal.Step, actions ...string) error {
	var failed marshal.StepError
	if !errors.As(err, &failed) {
		return err
	}
	c.failure = &stepFailure{Step: failed.Step, Kind: failed.Kind, Message: failed.Message}
	return errors.Join(c.print(total, changes, steps, actions...), err)
}

// print writes the report. The text has the line of each tab in a dry run and for open, and the counts of
// the named actions.
func (c *changer) print(total counts, changes []tabChange, steps []marshal.Step, actions ...string) error {
	out := c.app.Stdout
	if *c.asJSON {
		return writeJSON(out, report{
			DryRun: *c.dryRun, Profile: profileRef{ID: c.client.Profile().ID, Name: c.client.Profile().Name}, Summary: total,
			Tabs: append([]tabChange{}, changes...), Steps: append([]marshal.Step{}, steps...), Error: c.failure,
		})
	}
	if *c.dryRun || slices.Contains(actions, actionOpen) {
		for _, change := range changes {
			id := "-"
			if change.TabID != 0 {
				id = strconv.Itoa(change.TabID)
			}
			fmt.Fprintf(out, "%s\t%s\t%s\t%s\n", change.Action, id, change.Group, change.URL)
		}
	}
	parts := make([]string, len(actions))
	for i, action := range actions {
		parts[i] = fmt.Sprintf("%s %d", pastWords[action], *total.of(action))
	}
	suffix := ""
	if *c.dryRun {
		suffix = dryRunSuffix
	}
	fmt.Fprintf(out, "%s%s\n", strings.Join(parts, ", "), suffix)
	return nil
}

func (a *App) close(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	c.allowForce(flags)
	match := matchFlag(flags, "close the tabs")
	yes := flags.Bool("yes", false, "with --match: close the tabs")
	if err := parse(flags, args, 0, -1); err != nil {
		return err
	}
	if *match == "" {
		if *yes {
			return usageError{"--yes belongs to --match"}
		}
		return c.changeByID(ctx, flags.Args(), actionClose, marshal.CloseStep)
	}
	if flags.NArg() > 0 {
		return usageError{"give --match or tab ids, not both"}
	}
	if !*yes && !*c.dryRun {
		return usageError{"--match needs --dry-run, which shows the tabs, or --yes, which closes them"}
	}
	fits, err := matcher(*match)
	if err != nil {
		return err
	}
	if err := c.connect(ctx, false); err != nil {
		return err
	}
	var ids []int
	for _, tab := range c.state.SortedTabs() {
		if fits(tab.URL) {
			ids = append(ids, tab.ID)
		}
	}
	return c.changeTabs(ctx, actionClose, ids, "", marshal.CloseStep(ids))
}

func (a *App) unpin(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	c.allowForce(flags)
	if err := parse(flags, args, 1, -1); err != nil {
		return err
	}
	return c.changeByID(ctx, flags.Args(), actionUnpin, marshal.UnpinStep)
}

func (c *changer) changeByID(ctx context.Context, args []string, action string, step func([]int) marshal.Step) error {
	ids, err := parseIDs(args)
	if err != nil {
		return err
	}
	if err := c.connect(ctx, false); err != nil {
		return err
	}
	return c.changeTabs(ctx, action, ids, "", step(ids))
}

func (a *App) reload(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	c.allowForce(flags)
	title := flags.String(flagGroup, "", "reload every tab of the groups with this `title`, in all windows")
	if err := parse(flags, args, 0, -1); err != nil {
		return err
	}
	if *title == "" {
		return c.changeByID(ctx, flags.Args(), actionReload, marshal.ReloadStep)
	}
	if flags.NArg() > 0 {
		return usageError{"give --group or tab ids, not both"}
	}
	if err := c.connect(ctx, false); err != nil {
		return err
	}
	titles := titlesOf(c.state)
	var ids []int
	for _, tab := range c.state.SortedTabs() {
		if tab.GroupID != marshal.NoGroup && titles[tab.GroupID] == *title {
			ids = append(ids, tab.ID)
		}
	}
	if len(ids) == 0 {
		return fmt.Errorf("no tabs in a group titled %q, run \"marshal groups\" for the titles", *title)
	}
	return c.changeTabs(ctx, actionReload, ids, "", marshal.ReloadStep(ids))
}

func (a *App) move(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	c.allowForce(flags)
	if err := parse(flags, args, 2, 2); err != nil {
		return err
	}
	values, err := parseIDs(flags.Args())
	if err != nil {
		return err
	}
	if values[1] < -1 {
		return usageError{"the index is 0 or more, or -1 for the end"}
	}
	if err := c.connect(ctx, false); err != nil {
		return err
	}
	return c.changeTabs(ctx, actionMove, values[:1], "", marshal.MoveTabStep(values[0], values[1]))
}

func (a *App) group(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	c.allowForce(flags)
	color := flags.String(flagColor, rules.DefaultColor, colorUsage)
	if err := parse(flags, args, 2, -1); err != nil {
		return err
	}
	title := flags.Arg(0)
	if title == "" {
		return usageError{"the group title is empty"}
	}
	if err := checkColor(*color); err != nil {
		return err
	}
	ids, err := parseIDs(flags.Args()[1:])
	if err != nil {
		return err
	}
	if err := c.connect(ctx, false); err != nil {
		return err
	}
	windowID, groupID := 0, marshal.NoGroup
	for _, tab := range c.state.Tabs {
		if tab.ID == ids[0] {
			windowID = tab.WindowID
		}
	}
	for _, existing := range c.state.Groups {
		if existing.WindowID == windowID && existing.Title == title {
			groupID = existing.ID
			break
		}
	}
	return c.changeTabs(ctx, actionGroup, ids, title, marshal.GroupStep(windowID, groupID, title, *color, ids))
}

// open puts each URL in a background tab, without focus. With a title the tab goes into that group. Without one
// the rules file names the group, and a page that fits no rule gets no group. When the group already has the
// page, its tab is reloaded instead.
func (a *App) open(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	c.allowForce(flags)
	title := flags.String(flagGroup, "", "`title` of the group for the tabs; it is created when it does not exist; without it the rules file names the group")
	color := flags.String(flagColor, defaultOpenColor, colorUsage)
	if err := parse(flags, args, 1, -1); err != nil {
		return err
	}
	given := map[string]bool{}
	flags.Visit(func(f *flag.Flag) { given[f.Name] = true })
	// A script with an empty variable must not open its pages somewhere else.
	if given[flagGroup] && *title == "" {
		return usageError{"the group title is empty"}
	}
	if given[flagColor] && !given[flagGroup] {
		return usageError{"--color belongs to --group"}
	}
	if err := checkColor(*color); err != nil {
		return err
	}
	for _, raw := range flags.Args() {
		if parsed, err := url.Parse(raw); err != nil || parsed.Scheme == "" {
			return usageError{fmt.Sprintf("%q is not a full URL, write it with https://", raw)}
		}
	}
	if err := c.connect(ctx, false); err != nil {
		return err
	}
	groupIDs := map[string]int{}
	for _, existing := range slices.Backward(c.state.Groups) {
		groupIDs[existing.Title] = existing.ID
	}
	var steps []marshal.Step
	var changes []tabChange
	for _, u := range flags.Args() {
		// The same page twice in one call is one tab.
		if slices.ContainsFunc(changes, func(change tabChange) bool { return rules.SamePage(change.URL, u) }) {
			continue
		}
		target := rules.GroupRule{Name: *title, Color: *color}
		if *title == "" {
			target, _ = c.cfg.Rule(u)
		}
		if tabID, found := c.openTab(u, target.Name); found {
			steps = append(steps, marshal.ReloadStep([]int{tabID}))
			changes = append(changes, tabChange{Action: actionReload, TabID: tabID, Group: target.Name, URL: u})
			continue
		}
		groupID, exists := groupIDs[target.Name]
		if target.Name == "" || !exists {
			if c.state.LastWindowID == 0 {
				return errors.New("the browser has no open window")
			}
			groupID = marshal.NoGroup
			// The next tabs with this title go into the group that this step creates.
			groupIDs[target.Name] = marshal.GroupOfStep(len(steps))
		}
		steps = append(steps, marshal.OpenStep(c.state.LastWindowID, groupID, target.Name, target.Color, u))
		changes = append(changes, tabChange{Action: actionOpen, Group: target.Name, URL: u})
	}
	result, err := c.apply(ctx, steps)
	for _, opened := range result.Opened {
		if opened.Step >= 0 && opened.Step < len(changes) {
			changes[opened.Step].TabID = opened.TabID
		}
	}
	if err != nil {
		done := max(0, min(result.Done, len(steps)))
		return c.printFailure(err, countChanges(changes[:done]), changes[:done], steps[:done], actionOpen, actionReload)
	}
	return c.print(countChanges(changes), changes, steps, actionOpen, actionReload)
}

// openTab finds a tab with the page in the groups with the title. A tab in any other place can hold a form that
// a person is filling, so it is never taken for a reload.
func (c *changer) openTab(u, title string) (int, bool) {
	if title == "" {
		return 0, false
	}
	titles := titlesOf(c.state)
	for _, tab := range c.state.SortedTabs() {
		if tab.GroupID != marshal.NoGroup && titles[tab.GroupID] == title && rules.SamePage(tab.URL, u) {
			return tab.ID, true
		}
	}
	return 0, false
}

func (a *App) sync(ctx context.Context, flags *flag.FlagSet, args []string) error {
	c := a.newChanger(flags)
	if err := parse(flags, args, 0, 0); err != nil {
		return err
	}
	if err := c.connect(ctx, true); err != nil {
		return err
	}
	plan := rules.Build(c.state, c.cfg)
	var failed error
	if *c.dryRun {
		if _, err := c.apply(ctx, plan.Steps); err != nil {
			return err
		}
	} else {
		plan, failed = rules.Sync(ctx, c.browser(), c.cfg)
	}
	changes := []tabChange{}
	for _, step := range plan.Steps {
		if step.Kind != marshal.StepClose && step.Kind != marshal.StepGroup {
			continue
		}
		// The steps were made from a newer state than c.state, so a tab can be unknown here.
		for _, id := range step.TabIDs {
			found, err := c.changesFor(step.Kind, []int{id}, step.Title)
			if err != nil {
				found = []tabChange{{Action: step.Kind, TabID: id, Group: step.Title}}
			}
			changes = append(changes, found...)
		}
	}
	total := counts{Closed: plan.Summary.Closed, Grouped: plan.Summary.Grouped, Moved: plan.Summary.Moved}
	if failed == nil {
		return c.print(total, changes, plan.Steps, actionClose, actionGroup, actionMove)
	}
	if !errors.As(failed, &marshal.StepError{}) && len(plan.Steps) > 0 {
		c.failure = &stepFailure{Step: len(plan.Steps), Message: failed.Error()}
		return errors.Join(c.print(total, changes, plan.Steps, actionClose, actionGroup, actionMove), failed)
	}
	return c.printFailure(failed, total, changes, plan.Steps, actionClose, actionGroup, actionMove)
}

func parseIDs(args []string) ([]int, error) {
	if len(args) == 0 {
		return nil, usageError{"give at least one tab id, \"marshal tabs\" prints them"}
	}
	ids := make([]int, 0, len(args))
	for _, arg := range args {
		id, err := strconv.Atoi(arg)
		if err != nil {
			return nil, usageError{fmt.Sprintf("%q is not a number", arg)}
		}
		ids = append(ids, id)
	}
	return ids, nil
}

func checkColor(color string) error {
	if !slices.Contains(rules.Colors(), color) {
		return usageError{fmt.Sprintf("unknown color %q, use one of: %s", color, strings.Join(rules.Colors(), ", "))}
	}
	return nil
}
