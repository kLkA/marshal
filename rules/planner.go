package rules

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/strip"
)

const (
	fragmentSeparator = "#"
	rankPinned        = 3
	rankProtected     = 2
	rankActive        = 1
	atTheEnd          = -1
)

var routeFragmentPrefixes = []string{"/", "!"}

// Summary counts the tabs that a plan closes, groups and moves.
type Summary struct {
	Closed  int `json:"closed"`
	Grouped int `json:"grouped"`
	Moved   int `json:"moved"`
}

func (s Summary) String() string {
	return fmt.Sprintf("closed %d, grouped %d, moved %d", s.Closed, s.Grouped, s.Moved)
}

// Plan is the list of steps that brings the browser in line with the rules.
type Plan struct {
	Steps   []marshal.Step `json:"steps"`
	Summary Summary        `json:"summary"`
}

// Build plans a full sync of the state. It changes nothing.
func Build(state marshal.State, cfg Config) Plan {
	p := newPlanner(state, cfg)
	p.closeDuplicates()
	p.gather()
	p.arrange()
	return p.plan
}

// Sync brings the browser in line with the rules and returns the steps that it sent. It works in three
// requests and reads the state before each one, because a page can refuse to close and the browser decides
// where a new group stands: close duplicates, make the groups, order the tab strip. After an error the
// plan holds the steps that were done and counts their tabs. The position in a StepError counts the steps of
// all requests, so it is the number of steps in the plan.
func Sync(ctx context.Context, browser marshal.Browser, cfg Config) (Plan, error) {
	done := Plan{Steps: []marshal.Step{}}
	// send returns the number of steps that were done.
	send := func(steps []marshal.Step) (int, error) {
		if len(steps) == 0 {
			return 0, nil
		}
		result, err := browser.Apply(ctx, steps)
		if err != nil {
			// Result.Done comes from outside, so it is not trusted as an index.
			steps = steps[:max(0, min(result.Done, len(steps)))]
			if failed, ok := errors.AsType[marshal.StepError](err); ok {
				failed.Step = len(done.Steps) + len(steps)
				failed.Result.Done = failed.Step
				err = failed
			}
		}
		done.add(steps)
		return len(steps), err
	}

	state, err := browser.State(ctx)
	if err != nil {
		return done, err
	}
	first := Build(state, cfg)
	closes := slices.DeleteFunc(first.Steps, func(step marshal.Step) bool { return step.Kind != marshal.StepClose })
	if len(closes) > 0 {
		if _, err := send(closes); err != nil {
			return done, err
		}
		if state, err = browser.State(ctx); err != nil {
			return done, err
		}
	}

	second := newPlanner(state, cfg)
	second.gather()
	second.arrange()
	if second.beforeOrder > 0 {
		if _, err := send(second.plan.Steps[:second.beforeOrder]); err != nil {
			return done, err
		}
		if state, err = browser.State(ctx); err != nil {
			return done, err
		}
	}

	third := newPlanner(state, cfg)
	third.joined, third.starts = second.joined, second.starts
	third.order(second.changed())
	count, err := send(third.plan.Steps)
	reached := newPlanner(state, cfg)
	for _, step := range third.plan.Steps[:count] {
		reached.Apply(step)
	}
	done.Summary.Moved += reached.countMoved(second.before)
	return done, err
}

// add appends steps that were done and counts the tabs that they closed, grouped and moved to another window.
func (p *Plan) add(steps []marshal.Step) {
	p.Steps = append(p.Steps, steps...)
	for _, step := range steps {
		switch step.Kind {
		case marshal.StepClose:
			p.Summary.Closed += len(step.TabIDs)
		case marshal.StepGroup:
			p.Summary.Grouped += len(step.TabIDs)
		case marshal.StepMoveTab:
			// Only the moves of gather name a window. The others are counted when the order is known.
			if step.WindowID != 0 {
				p.Summary.Moved += len(step.TabIDs)
			}
		}
	}
}

type planner struct {
	*strip.Strip
	cfg  Config
	plan Plan
	// joined holds the tabs that the plan puts into a group. They stand at the end of it.
	joined []int
	// starts holds the index of each protected group before the tabs are grouped.
	starts map[int]int
	// before holds the tabs of each window that a sync may move, in their order before they are grouped.
	before map[int][]int
	// beforeOrder is the number of steps before the ordering starts.
	beforeOrder int
}

func newPlanner(state marshal.State, cfg Config) *planner {
	return &planner{Strip: strip.New(state), cfg: cfg, starts: map[int]int{}, before: map[int][]int{}, plan: Plan{Steps: []marshal.Step{}}}
}

// do adds a step to the plan and applies it to the model.
func (p *planner) do(step marshal.Step) {
	p.Apply(step)
	p.plan.Steps = append(p.plan.Steps, step)
}

// gather moves the tabs without a group from the other windows to the window with the most tabs. A tab
// whose URL is already open there stays where it is.
func (p *planner) gather() {
	target, largest := 0, 0
	for _, id := range p.WindowIDs() {
		if len(p.Windows[id]) > largest {
			target, largest = id, len(p.Windows[id])
		}
	}
	open := map[string]bool{}
	for _, tab := range p.Windows[target] {
		open[dedupKey(tab.URL)] = true
	}
	for _, id := range p.WindowIDs() {
		if id == target {
			continue
		}
		for _, tab := range slices.Clone(p.Windows[id]) {
			if tab.Pinned || tab.GroupID != marshal.NoGroup || open[dedupKey(tab.URL)] {
				continue
			}
			open[dedupKey(tab.URL)] = true
			p.do(marshal.MoveTabToWindowStep(tab.ID, target))
			p.plan.Summary.Moved++
		}
	}
}

func (p *planner) closeDuplicates() {
	for _, id := range p.WindowIDs() {
		if closed := p.duplicates(p.Windows[id]); len(closed) > 0 {
			p.do(marshal.CloseStep(closed))
			p.plan.Summary.Closed += len(closed)
		}
	}
}

func (p *planner) duplicates(tabs []marshal.Tab) []int {
	keepers := map[string]marshal.Tab{}
	for _, tab := range tabs {
		key := dedupKey(tab.URL)
		if keeper, found := keepers[key]; !found || p.keepRank(tab) > p.keepRank(keeper) {
			keepers[key] = tab
		}
	}
	var closed []int
	for _, tab := range tabs {
		key := dedupKey(tab.URL)
		if key == "" || tab.Pinned || keepers[key].ID == tab.ID {
			continue
		}
		if p.cfg.Protection != Relaxed && p.isProtected(tab) {
			continue
		}
		closed = append(closed, tab.ID)
	}
	return closed
}

func (p *planner) keepRank(tab marshal.Tab) int {
	switch {
	case tab.Pinned:
		return rankPinned
	case p.isProtected(tab):
		return rankProtected
	case tab.Active:
		return rankActive
	}
	return 0
}

func (p *planner) isProtected(tab marshal.Tab) bool {
	return tab.GroupID != marshal.NoGroup && p.cfg.isProtected(p.Title(tab.GroupID))
}

// arrange groups the tabs, orders the tab strips and counts the tabs that get another place.
func (p *planner) arrange() {
	for _, id := range p.WindowIDs() {
		p.before[id] = p.free(id)
		for i, tab := range slices.Backward(p.Windows[id]) {
			if p.isProtected(tab) {
				p.starts[tab.GroupID] = i
			}
		}
	}
	for _, id := range p.WindowIDs() {
		p.groupWindow(id)
	}
	p.beforeOrder = len(p.plan.Steps)

	// The target order does not depend on where the protected groups stand, so it can be counted first.
	for id, ids := range p.before {
		p.plan.Summary.Moved += countDifferent(ids, p.targetOrder(id))
	}
	p.order(p.changed())
}

// countMoved counts the tabs that stand at another place than in before.
func (p *planner) countMoved(before map[int][]int) int {
	moved := 0
	for id, ids := range before {
		moved += countDifferent(ids, p.free(id))
	}
	return moved
}

func countDifferent(before, after []int) int {
	different := 0
	for i := range min(len(before), len(after)) {
		if before[i] != after[i] {
			different++
		}
	}
	return different
}

func (p *planner) changed() bool {
	return p.plan.Summary.Grouped > 0 || p.plan.Summary.Moved > 0
}

// free lists the tabs of a window that a sync may move.
func (p *planner) free(windowID int) []int {
	var ids []int
	for _, tab := range p.Windows[windowID] {
		if !tab.Pinned && !p.isProtected(tab) {
			ids = append(ids, tab.ID)
		}
	}
	return ids
}

func (p *planner) targetOrder(windowID int) []int {
	var ids []int
	for _, b := range p.freeBlocks(windowID) {
		ids = append(ids, b.tabs...)
	}
	return ids
}

func (p *planner) groupWindow(windowID int) {
	for rule, group := range p.cfg.Groups {
		existing := marshal.NoGroup
		var members []marshal.Tab
		for _, tab := range p.Windows[windowID] {
			if tab.Pinned || p.isProtected(tab) || p.ruleFor(tab) != rule {
				continue
			}
			members = append(members, tab)
			if existing == marshal.NoGroup && tab.GroupID != marshal.NoGroup && p.Title(tab.GroupID) == group.Name {
				existing = tab.GroupID
			}
		}
		var joining []int
		for _, tab := range members {
			if existing == marshal.NoGroup || tab.GroupID != existing {
				joining = append(joining, tab.ID)
			}
		}
		if len(joining) == 0 {
			continue
		}
		p.do(marshal.GroupStep(windowID, existing, group.Name, group.Color, joining))
		p.joined = append(p.joined, joining...)
		p.plan.Summary.Grouped += len(joining)
	}
}

func (p *planner) ruleFor(tab marshal.Tab) int {
	if rule := p.cfg.match(tab.URL); rule != noRule {
		return rule
	}
	return p.cfg.ruleNamed(p.Title(tab.GroupID))
}

// block is a group with its tabs in the wanted order, or one tab without a group.
type block struct {
	groupID int
	tabs    []int
}

// blocks splits a window into its pinned tabs, the blocks that a sync may move, and the protected groups.
func (p *planner) blocks(windowID int) (pinned int, free, protected []block) {
	at := map[int]int{}
	for _, tab := range p.Windows[windowID] {
		if tab.Pinned {
			pinned++
			continue
		}
		list := &free
		if p.isProtected(tab) {
			list = &protected
		}
		if position, seen := at[tab.GroupID]; seen && tab.GroupID != marshal.NoGroup {
			(*list)[position].tabs = append((*list)[position].tabs, tab.ID)
			continue
		}
		at[tab.GroupID] = len(*list)
		*list = append(*list, block{groupID: tab.GroupID, tabs: []int{tab.ID}})
	}
	return pinned, free, protected
}

// freeBlocks returns the blocks in the wanted order: the groups of the rules, other groups, single tabs.
func (p *planner) freeBlocks(windowID int) []block {
	_, free, _ := p.blocks(windowID)
	for _, b := range free {
		slices.SortStableFunc(b.tabs, func(a, b int) int {
			return slices.Index(p.joined, a) - slices.Index(p.joined, b)
		})
	}
	rank := func(b block) int {
		if b.groupID == marshal.NoGroup {
			return len(p.cfg.Groups) + 1
		}
		if rule := p.cfg.ruleNamed(p.Title(b.groupID)); rule != noRule {
			return rule
		}
		return len(p.cfg.Groups)
	}
	slices.SortStableFunc(free, func(a, b block) int { return rank(a) - rank(b) })
	return free
}

// order plans the moves. A protected group is never moved by a step: with the strict protection the other
// tabs are placed around it, so that as many tabs stand on its left as before, or a few more when the next
// block does not end there. With the relaxed protection it ends up on the right when something changes.
func (p *planner) order(changed bool) {
	for _, windowID := range p.WindowIDs() {
		if p.cfg.Protection == Relaxed && !changed {
			continue
		}
		pinned, _, protected := p.blocks(windowID)
		position := pinned
		placeProtected := func(all bool) {
			for len(protected) > 0 && (all || p.cfg.Protection != Relaxed && position >= p.starts[protected[0].groupID]) {
				p.makeRoomFor(windowID, position, protected[0])
				position += len(protected[0].tabs)
				protected = protected[1:]
			}
		}
		for _, b := range p.freeBlocks(windowID) {
			placeProtected(false)
			p.place(windowID, position, b)
			position += len(b.tabs)
		}
		placeProtected(true)
	}
}

// makeRoomFor moves the tabs that stand between position and the protected block to the end.
func (p *planner) makeRoomFor(windowID, position int, protected block) {
	for {
		tab := p.Windows[windowID][position]
		switch tab.GroupID {
		case protected.groupID:
			return
		case marshal.NoGroup:
			p.do(marshal.MoveTabStep(tab.ID, atTheEnd))
		default:
			p.do(marshal.MoveGroupStep(windowID, tab.GroupID, atTheEnd))
		}
	}
}

// place puts a block at position. Everything on the left is already in place, so a move goes to the left.
func (p *planner) place(windowID, position int, b block) {
	if b.groupID != marshal.NoGroup && p.Windows[windowID][position].GroupID != b.groupID {
		p.do(marshal.MoveGroupStep(windowID, b.groupID, position))
	}
	for i, id := range b.tabs {
		if p.Windows[windowID][position+i].ID != id {
			p.do(marshal.MoveTabStep(id, position+i))
		}
	}
}

// SamePage reports whether two URLs are equal without the fragment. A fragment that is a route of the page
// (#/ or #!) counts. This is what a sync takes for a duplicate.
func SamePage(a, b string) bool { return dedupKey(a) == dedupKey(b) }

// dedupKey is the URL without its fragment. A fragment that is a route of the page (#/ or #!) stays.
func dedupKey(rawURL string) string {
	base, fragment, _ := strings.Cut(rawURL, fragmentSeparator)
	for _, prefix := range routeFragmentPrefixes {
		if strings.HasPrefix(fragment, prefix) {
			return rawURL
		}
	}
	return base
}
