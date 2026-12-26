package rules

import (
	"fmt"
	"math/rand/v2"
	"reflect"
	"slices"
	"testing"

	"github.com/klka/marshal"
)

const (
	prURL     = "https://code.example.com/a/b/pull/1"
	ciURL1    = "https://code.example.com/a/b/actions/runs/1"
	ciURL2    = "https://code.example.com/a/b/actions/runs/2"
	otherURL  = "https://example.com/page"
	otherURL2 = "https://example.com/second"
)

var testConfig = Config{Groups: []GroupRule{
	{Name: "PR", Color: "blue", Match: []string{"code.example.com/*/*/pull/**"}},
	{Name: "CI", Color: "red", Match: []string{"code.example.com/*/*/actions/**"}},
}}

type tabOption func(*marshal.Tab)

func inGroup(id int) tabOption  { return func(tab *marshal.Tab) { tab.GroupID = id } }
func inWindow(id int) tabOption { return func(tab *marshal.Tab) { tab.WindowID = id } }
func pinned(tab *marshal.Tab)   { tab.Pinned = true }
func active(tab *marshal.Tab)   { tab.Active = true }

func stateOf(groups []marshal.Group, tabs ...marshal.Tab) marshal.State {
	next := map[int]int{}
	for i := range tabs {
		tabs[i].Index = next[tabs[i].WindowID]
		next[tabs[i].WindowID]++
	}
	return marshal.State{Tabs: tabs, Groups: groups}
}

func tab(id int, url string, options ...tabOption) marshal.Tab {
	result := marshal.Tab{ID: id, WindowID: 1, GroupID: marshal.NoGroup, URL: url}
	for _, option := range options {
		option(&result)
	}
	return result
}

func assertSteps(t *testing.T, got []marshal.Step, want ...marshal.Step) {
	t.Helper()
	if len(want) == 0 && len(got) == 0 {
		return
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("steps\n got  %+v\n want %+v", got, want)
	}
}

func TestDedupKey(t *testing.T) {
	tests := []struct{ url, want string }{
		{"https://example.com/x#discussion_1", "https://example.com/x"},
		{"https://example.com/x", "https://example.com/x"},
		{"https://example.net/app#/discover", "https://example.net/app#/discover"},
		{"https://example.net/app#!/discover", "https://example.net/app#!/discover"},
		{"", ""},
	}
	for _, test := range tests {
		if got := dedupKey(test.url); got != test.want {
			t.Errorf("dedupKey(%q) = %q, want %q", test.url, got, test.want)
		}
	}
}

func TestBuildClosesDuplicates(t *testing.T) {
	tests := []struct {
		name string
		tabs []marshal.Tab
		want []int
	}{
		{"leftmost stays", []marshal.Tab{tab(1, otherURL), tab(2, otherURL+"#x"), tab(3, otherURL2)}, []int{2}},
		{"active stays", []marshal.Tab{tab(1, otherURL), tab(2, otherURL, active)}, []int{1}},
		{"pinned stays", []marshal.Tab{tab(1, otherURL, pinned), tab(2, otherURL, active)}, []int{2}},
		{"pinned is never closed", []marshal.Tab{tab(1, otherURL, pinned), tab(2, otherURL, pinned)}, nil},
		{"windows are separate", []marshal.Tab{tab(1, otherURL), tab(2, otherURL, inWindow(2))}, nil},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			plan := Build(stateOf(nil, test.tabs...), Config{})
			if test.want == nil {
				assertSteps(t, plan.Steps)
				return
			}
			assertSteps(t, plan.Steps, marshal.CloseStep(test.want))
			if plan.Summary.Closed != len(test.want) {
				t.Errorf("closed %d, want %d", plan.Summary.Closed, len(test.want))
			}
		})
	}
}

func TestBuildSkipsEmptyURLs(t *testing.T) {
	plan := Build(stateOf(nil, tab(1, ""), tab(2, "")), Config{})
	assertSteps(t, plan.Steps)
}

func TestBuildGroupsAndOrders(t *testing.T) {
	groups := []marshal.Group{{ID: 7, WindowID: 1, Title: "CI", Color: "red"}}
	state := stateOf(groups, tab(1, ciURL1, inGroup(7)), tab(2, otherURL), tab(3, prURL), tab(4, ciURL2))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, marshal.NoGroup, "PR", "blue", []int{3}),
		marshal.GroupStep(1, 7, "CI", "red", []int{4}),
		marshal.MoveGroupStep(1, marshal.GroupOfStep(0), 0),
	)
	if want := (Summary{Grouped: 2, Moved: 4}); plan.Summary != want {
		t.Errorf("summary %+v, want %+v", plan.Summary, want)
	}
}

func TestBuildPutsJoiningTabAtTheEndOfItsGroup(t *testing.T) {
	groups := []marshal.Group{{ID: 7, WindowID: 1, Title: "CI"}}
	state := stateOf(groups, tab(1, otherURL), tab(2, ciURL1), tab(3, ciURL2, inGroup(7)))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, 7, "CI", "red", []int{2}),
		marshal.MoveGroupStep(1, 7, 0),
		marshal.MoveTabStep(3, 0),
	)
}

func TestBuildKeepsTheOrderInsideAGroup(t *testing.T) {
	groups := []marshal.Group{{ID: 7, WindowID: 1, Title: "CI"}}
	state := stateOf(groups, tab(1, ciURL2, inGroup(7)), tab(2, ciURL1, inGroup(7)))

	assertSteps(t, Build(state, testConfig).Steps)
}

func TestBuildKeepsPinnedTabsInPlace(t *testing.T) {
	state := stateOf(nil, tab(1, prURL, pinned), tab(2, otherURL), tab(3, prURL+"/files"))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, marshal.NoGroup, "PR", "blue", []int{3}),
		marshal.MoveGroupStep(1, marshal.GroupOfStep(0), 1),
	)
}

func TestBuildPutsOtherGroupsAfterRuleGroups(t *testing.T) {
	groups := []marshal.Group{{ID: 5, WindowID: 1, Title: "notes"}}
	state := stateOf(groups, tab(1, otherURL, inGroup(5)), tab(2, otherURL2, inGroup(5)), tab(3, prURL))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, marshal.NoGroup, "PR", "blue", []int{3}),
		marshal.MoveGroupStep(1, marshal.GroupOfStep(0), 0),
	)
}

func TestBuildMovesTabOutOfHandMadeGroup(t *testing.T) {
	groups := []marshal.Group{{ID: 5, WindowID: 1, Title: "notes"}}
	state := stateOf(groups, tab(1, prURL, inGroup(5)), tab(2, otherURL, inGroup(5)))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, marshal.NoGroup, "PR", "blue", []int{1}),
		marshal.MoveGroupStep(1, marshal.GroupOfStep(0), 0),
	)
}

func TestBuildMergesGroupsWithOneTitle(t *testing.T) {
	groups := []marshal.Group{{ID: 7, WindowID: 1, Title: "CI"}, {ID: 8, WindowID: 1, Title: "CI"}}
	state := stateOf(groups, tab(1, ciURL1, inGroup(7)), tab(2, ciURL2, inGroup(8)))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, 7, "CI", "red", []int{2}),
	)
}

func TestBuildIgnoresRuleGroupThatLosesItsLastTab(t *testing.T) {
	groups := []marshal.Group{{ID: 9, WindowID: 1, Title: "CI"}}
	state := stateOf(groups, tab(1, prURL, inGroup(9)), tab(2, ciURL1))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps,
		marshal.GroupStep(1, marshal.NoGroup, "PR", "blue", []int{1}),
		marshal.GroupStep(1, marshal.NoGroup, "CI", "red", []int{2}),
	)
}

func TestBuildLeavesArrangedWindowAlone(t *testing.T) {
	groups := []marshal.Group{{ID: 7, WindowID: 1, Title: "CI"}}
	state := stateOf(groups, tab(1, otherURL, inGroup(7)), tab(2, ciURL1, inGroup(7)), tab(3, otherURL2))

	plan := Build(state, testConfig)

	assertSteps(t, plan.Steps)
	if plan.Steps == nil {
		t.Error("Steps must not be nil")
	}
}

func TestBuildSecondPlanIsEmpty(t *testing.T) {
	groups := []marshal.Group{{ID: 7, WindowID: 1, Title: "CI", Color: "red"}, {ID: 5, WindowID: 1, Title: "notes"}}
	state := stateOf(groups,
		tab(1, otherURL, pinned),
		tab(2, ciURL2, inGroup(7)),
		tab(3, otherURL2, inGroup(5)),
		tab(4, prURL, inGroup(5)),
		tab(5, otherURL),
		tab(6, ciURL1),
		tab(7, prURL+"#discussion_1"),
		tab(8, "https://example.com/third"),
	)

	first := Build(state, testConfig)
	if len(first.Steps) == 0 {
		t.Fatal("the first plan is empty")
	}
	second := Build(simulate(state, first.Steps), testConfig)

	assertSteps(t, second.Steps)
}

// simulate applies steps to a state. It is written apart from the model of the planner, so an error in
// one of them shows up as a difference.
func simulate(state marshal.State, steps []marshal.Step) marshal.State {
	tabs := state.SortedTabs()
	groups := slices.Clone(state.Groups)
	takeOut := func(ids []int) []marshal.Tab {
		var taken []marshal.Tab
		for _, id := range ids {
			at := slices.IndexFunc(tabs, func(tab marshal.Tab) bool { return tab.ID == id })
			taken = append(taken, tabs[at])
			tabs = slices.Delete(tabs, at, at+1)
		}
		return taken
	}
	// put inserts before the tab that stands at index in the window.
	put := func(window, index int, moved []marshal.Tab) {
		at, seen := len(tabs), 0
		for i, tab := range tabs {
			if tab.WindowID != window {
				continue
			}
			if seen == index {
				at = i
				break
			}
			seen++
			at = i + 1
		}
		for i := range moved {
			moved[i].WindowID = window
		}
		tabs = slices.Insert(tabs, at, moved...)
	}
	createdBy := map[int]int{}
	for position, step := range steps {
		groupID := step.GroupID
		if groupID < marshal.NoGroup {
			groupID = createdBy[-2-groupID]
		}
		switch step.Kind {
		case marshal.StepClose:
			takeOut(step.TabIDs)
		case marshal.StepGroup:
			if groupID == marshal.NoGroup {
				groupID = 100 + len(groups)
				groups = append(groups, marshal.Group{ID: groupID, WindowID: step.WindowID, Title: step.Title, Color: step.Color})
				createdBy[position] = groupID
			}
			// The browser takes the tabs from left to right. A tab on the left of the group joins on its left side.
			var joinLeft, joinRight []int
			start, end, index, oldGroup := -1, -1, 0, marshal.NoGroup
			for _, tab := range tabs {
				if tab.WindowID != step.WindowID {
					continue
				}
				if step.GroupID == marshal.NoGroup && end < 0 && len(joinRight) > 0 && (oldGroup == marshal.NoGroup || tab.GroupID != oldGroup) {
					end = index
				}
				switch {
				case !slices.Contains(step.TabIDs, tab.ID):
					if tab.GroupID == groupID {
						if start < 0 {
							start = index
						}
						end = index + 1
					}
					index++
				case step.GroupID != marshal.NoGroup && start < 0:
					joinLeft = append(joinLeft, tab.ID)
				default:
					if len(joinRight) == 0 {
						oldGroup = tab.GroupID
					}
					joinRight = append(joinRight, tab.ID)
				}
			}
			first, last := takeOut(joinLeft), takeOut(joinRight)
			for _, joining := range [][]marshal.Tab{first, last} {
				for i := range joining {
					joining[i].GroupID = groupID
				}
			}
			put(step.WindowID, end, last)
			put(step.WindowID, start, first)
		case marshal.StepMoveTab:
			moved := takeOut(step.TabIDs)
			window := step.WindowID
			if window == 0 {
				window = moved[0].WindowID
			}
			put(window, step.Index, moved)
		case marshal.StepMoveGroup:
			var members []int
			for _, tab := range tabs {
				if tab.GroupID == groupID {
					members = append(members, tab.ID)
				}
			}
			put(step.WindowID, step.Index, takeOut(members))
		}
	}
	next := map[int]int{}
	for i := range tabs {
		tabs[i].Index = next[tabs[i].WindowID]
		next[tabs[i].WindowID]++
	}
	return marshal.State{Tabs: tabs, Groups: groups}
}

var keepGroup = []marshal.Group{{ID: 7, WindowID: 1, Title: "keep: reading"}}

func protecting(protection string) Config {
	return Config{Protected: []string{"task-", "keep:"}, Protection: protection, Groups: testConfig.Groups}
}

func TestBuildDuplicatesAndProtectedGroups(t *testing.T) {
	both := stateOf(keepGroup, tab(1, prURL, inGroup(7)), tab(2, prURL, inGroup(7)))
	assertSteps(t, Build(both, protecting("")).Steps)
	assertSteps(t, Build(both, protecting(Relaxed)).Steps, marshal.CloseStep([]int{2}))

	// A copy outside the group is closed, the protected tab stays.
	outside := stateOf(keepGroup, tab(1, prURL, active), tab(2, prURL, inGroup(7)))
	assertSteps(t, Build(outside, protecting(Strict)).Steps, marshal.CloseStep([]int{1}))

	// A pinned copy wins, but it does not close the protected one.
	withPinned := stateOf(keepGroup, tab(1, prURL, pinned), tab(2, prURL, inGroup(7)))
	assertSteps(t, Build(withPinned, protecting(Strict)).Steps)
	assertSteps(t, Build(withPinned, protecting(Relaxed)).Steps, marshal.CloseStep([]int{2}))
}

func TestBuildNeverGroupsProtectedTabs(t *testing.T) {
	state := stateOf(keepGroup, tab(1, prURL, inGroup(7)))
	for _, protection := range []string{Strict, Relaxed} {
		assertSteps(t, Build(state, protecting(protection)).Steps)
	}
	if plan := Build(state, testConfig); plan.Summary.Grouped != 1 {
		t.Errorf("without a protected prefix the tab must be grouped, got %+v", plan.Summary)
	}
}

func idsOf(state marshal.State) []int {
	var ids []int
	for _, tab := range state.SortedTabs() {
		ids = append(ids, tab.ID)
	}
	return ids
}

func TestBuildPlacesTheOtherTabsAroundAProtectedGroup(t *testing.T) {
	state := stateOf(keepGroup,
		tab(1, otherURL),
		tab(2, "https://example.com/r1", inGroup(7)), tab(3, "https://example.com/r2", inGroup(7)),
		tab(4, otherURL2), tab(5, prURL))

	strict := simulate(state, Build(state, protecting(Strict)).Steps)
	if got, want := idsOf(strict), []int{5, 2, 3, 1, 4}; !slices.Equal(got, want) {
		t.Errorf("strict: got %v, want %v", got, want)
	}
	relaxed := simulate(state, Build(state, protecting(Relaxed)).Steps)
	if got, want := idsOf(relaxed), []int{5, 1, 4, 2, 3}; !slices.Equal(got, want) {
		t.Errorf("relaxed: got %v, want %v", got, want)
	}
}

func newRandom(seed uint64) *rand.Rand { return rand.New(rand.NewPCG(seed, 1)) }

// randomState has two windows with rule groups, other groups, protected groups, pinned and equal tabs.
func randomState(random *rand.Rand) marshal.State {
	urls := []string{prURL, prURL + "/files", ciURL1, ciURL2, otherURL, otherURL2, otherURL + "#a", ""}
	titles := []string{"PR", "CI", "notes", "keep: a", "keep: b", "CI", ""}
	var state marshal.State
	id := 1
	for window := 1; window <= 2; window++ {
		index := 0
		add := func(group int, pinned bool) {
			state.Tabs = append(state.Tabs, marshal.Tab{ID: id, WindowID: window, Index: index, GroupID: group,
				URL: urls[random.IntN(len(urls))], Pinned: pinned, Active: index == 2})
			id++
			index++
		}
		for range random.IntN(3) {
			add(marshal.NoGroup, true)
		}
		for range random.IntN(7) {
			if random.IntN(2) == 0 {
				add(marshal.NoGroup, false)
				continue
			}
			group := 10*window + len(state.Groups)
			state.Groups = append(state.Groups, marshal.Group{ID: group, WindowID: window, Title: titles[random.IntN(len(titles))]})
			for range 1 + random.IntN(3) {
				add(group, false)
			}
		}
	}
	return state
}

func protectedTabs(state marshal.State, cfg Config) map[int][]string {
	found := map[int][]string{}
	for _, group := range state.Groups {
		if cfg.isProtected(group.Title) {
			for _, tab := range state.SortedTabs() {
				if tab.GroupID == group.ID {
					found[group.ID] = append(found[group.ID], fmt.Sprint(tab.ID, tab.WindowID))
				}
			}
		}
	}
	return found
}

func TestBuildOnRandomStates(t *testing.T) {
	for seed := range uint64(5000) {
		state := randomState(newRandom(seed))
		for _, protection := range []string{Strict, Relaxed} {
			cfg := protecting(protection)
			plan := Build(state, cfg)
			result := simulate(state, plan.Steps)
			if len(result.Tabs) != len(state.Tabs)-plan.Summary.Closed {
				t.Fatalf("seed %d, %s: %d tabs of %d are left, closed %d", seed, protection, len(result.Tabs), len(state.Tabs), plan.Summary.Closed)
			}
			if again := Build(result, cfg); len(again.Steps) != 0 {
				t.Fatalf("seed %d, %s: the second plan is not empty\nstate %+v\nfirst %+v\nsecond %+v", seed, protection, state, plan.Steps, again.Steps)
			}
			if protection == Relaxed {
				continue
			}
			if before, after := protectedTabs(state, cfg), protectedTabs(result, cfg); !reflect.DeepEqual(before, after) {
				t.Fatalf("seed %d: protected tabs %v became %v", seed, before, after)
			}
			if err := cfg.Check(state, plan.Steps); err != nil {
				t.Fatalf("seed %d: the guard refuses the plan: %v", seed, err)
			}
		}
	}
}

func TestBuildMovesLooseTabsToLargestWindow(t *testing.T) {
	state := stateOf(nil,
		tab(1, otherURL),
		tab(2, otherURL2),
		tab(6, "https://example.com/third"),
		tab(7, "https://example.com/fourth"),
		tab(3, prURL, inWindow(2)),
		tab(4, ciURL1, inWindow(2), pinned),
		tab(5, ciURL2, inWindow(2), inGroup(9)),
	)
	plan := Build(state, testConfig)
	var moved []marshal.Step
	for _, step := range plan.Steps {
		if step.Kind == marshal.StepMoveTab && step.WindowID == 1 && step.TabIDs[0] == 3 {
			moved = append(moved, step)
		}
	}
	if len(moved) == 0 {
		t.Fatalf("loose tab 3 was not moved to window 1: %+v", plan.Steps)
	}
	for _, step := range plan.Steps {
		if step.Kind == marshal.StepMoveTab && step.WindowID == 1 && (step.TabIDs[0] == 4 || step.TabIDs[0] == 5) {
			t.Fatalf("pinned or grouped tab moved: %+v", step)
		}
	}
}
