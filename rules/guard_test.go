package rules

import (
	"context"
	"errors"
	"reflect"
	"testing"

	"github.com/klka/marshal"
)

// guardState is: 1 | keep(2 3) | 4 | notes(5) and a second window with 6.
func guardState() marshal.State {
	groups := append([]marshal.Group{{ID: 9, WindowID: 1, Title: "notes"}}, keepGroup...)
	return stateOf(groups, tab(1, otherURL), tab(2, otherURL2, inGroup(7)), tab(3, prURL, inGroup(7)),
		tab(4, ciURL1), tab(5, ciURL2, inGroup(9)), tab(6, otherURL, inWindow(2)))
}

func TestCheck(t *testing.T) {
	tests := []struct {
		name    string
		step    marshal.Step
		refused bool
	}{
		{"close inside", marshal.CloseStep([]int{1, 2}), true},
		{"close outside", marshal.CloseStep([]int{1, 4}), false},
		{"reload inside", marshal.ReloadStep([]int{3}), true},
		{"reload outside", marshal.ReloadStep([]int{4}), false},
		{"take a tab out", marshal.GroupStep(1, 9, "notes", "", []int{2}), true},
		{"put a tab in", marshal.GroupStep(1, 7, "keep: reading", "", []int{1}), true},
		{"group outside", marshal.GroupStep(1, 9, "notes", "", []int{1}), false},
		{"new group with a protected title", marshal.GroupStep(1, marshal.NoGroup, "keep: new", "", []int{1}), false},
		{"open inside", marshal.OpenStep(1, 7, "", "", otherURL), true},
		{"open a new protected group", marshal.OpenStep(1, marshal.NoGroup, "keep: new", "", otherURL), false},
		{"open outside", marshal.OpenStep(1, 9, "", "", otherURL), false},
		{"move inside", marshal.MoveTabStep(2, 2), true},
		{"move out", marshal.MoveTabStep(2, 0), true},
		{"move between the protected tabs", marshal.MoveTabStep(4, 2), true},
		{"move between them from the left", marshal.MoveTabStep(1, 1), true},
		{"move over the group", marshal.MoveTabStep(4, 0), false},
		{"move next to the group", marshal.MoveTabStep(4, 1), false},
		{"move the group", marshal.MoveGroupStep(1, 7, 0), true},
		{"move another group", marshal.MoveGroupStep(1, 9, 0), false},
		{"unknown tab", marshal.CloseStep([]int{99}), false},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			steps := []marshal.Step{test.step}
			err := protecting(Strict).Check(guardState(), steps)
			var protected ProtectedError
			if errors.As(err, &protected) != test.refused {
				t.Errorf("strict: got %v, want refused %v", err, test.refused)
			}
			if test.refused && (protected.Group != "keep: reading" || protected.Step != test.step.Kind) {
				t.Errorf("got %+v", protected)
			}
			if err := protecting(Relaxed).Check(guardState(), steps); err != nil {
				t.Errorf("relaxed: %v", err)
			}
		})
	}
}

func TestCheckSeesTheEffectOfEarlierSteps(t *testing.T) {
	// Without tab 1 the index 1 is inside the protected group.
	steps := []marshal.Step{marshal.CloseStep([]int{1}), marshal.MoveTabStep(4, 1)}
	if err := protecting(Strict).Check(guardState(), steps); err == nil {
		t.Error("the second step lands inside the protected group and is not refused")
	}
}

// Two groups can have one title. A step names its group by id, so the check and the browser cannot mean
// different groups.
func TestCheckWithTwoGroupsOfOneTitle(t *testing.T) {
	cfg := Config{Protected: []string{"Work"}}
	state := marshal.State{
		Tabs: []marshal.Tab{
			{ID: 1, WindowID: 1, GroupID: marshal.NoGroup, URL: otherURL},
			{ID: 2, WindowID: 2, GroupID: 7, URL: otherURL2},
		},
		Groups: []marshal.Group{{ID: 7, WindowID: 2, Title: "Work"}},
	}
	create := marshal.GroupStep(1, marshal.NoGroup, "Work", "blue", []int{1})
	into := func(group int) []marshal.Step {
		return []marshal.Step{create, marshal.OpenStep(1, group, "Work", "", prURL)}
	}
	if err := cfg.Check(state, into(marshal.GroupOfStep(0))); err != nil {
		t.Errorf("the new group: %v", err)
	}
	if err := cfg.Check(state, into(7)); !errors.As(err, &ProtectedError{}) {
		t.Errorf("the protected group: got %v", err)
	}
}

type recorder struct {
	state   marshal.State
	applied [][]marshal.Step
}

func (r *recorder) State(context.Context) (marshal.State, error) { return r.state, nil }

func (r *recorder) Apply(_ context.Context, steps []marshal.Step) (marshal.Result, error) {
	r.applied = append(r.applied, steps)
	r.state = simulate(r.state, steps)
	return marshal.Result{Done: len(steps)}, nil
}

func TestGuardSendsNothingWhenOneStepIsRefused(t *testing.T) {
	browser := &recorder{state: guardState()}
	guarded := Guard(browser, protecting(Strict))

	_, err := guarded.Apply(context.Background(), []marshal.Step{marshal.CloseStep([]int{1}), marshal.CloseStep([]int{2})})
	if !errors.As(err, &ProtectedError{}) || len(browser.applied) != 0 {
		t.Errorf("got %v, applied %+v", err, browser.applied)
	}
	if _, err := guarded.Apply(context.Background(), []marshal.Step{marshal.CloseStep([]int{1})}); err != nil || len(browser.applied) != 1 {
		t.Errorf("got %v, applied %+v", err, browser.applied)
	}
}

// refusing fails at one step, counted over all requests.
type refusing struct {
	*recorder
	left int
}

func (r *refusing) Apply(ctx context.Context, steps []marshal.Step) (marshal.Result, error) {
	if len(steps) <= r.left {
		r.left -= len(steps)
		return r.recorder.Apply(ctx, steps)
	}
	done, _ := r.recorder.Apply(ctx, steps[:r.left])
	return done, marshal.StepError{Step: r.left, Kind: steps[r.left].Kind, Result: done}
}

func TestSyncReportsWhatWasDoneBeforeAFailure(t *testing.T) {
	// The first request closes 2, the second one moves 9 from the other window and makes two groups, the third
	// one orders the strip.
	state := stateOf(nil, tab(1, otherURL), tab(2, otherURL), tab(3, otherURL2), tab(4, ciURL1), tab(5, prURL), tab(9, "https://example.com/9", inWindow(2)))
	whole, err := Sync(context.Background(), &recorder{state: state}, testConfig)
	if err != nil || len(whole.Steps) != 6 {
		t.Fatalf("got %+v, %v", whole, err)
	}
	moved := map[int]int{}
	for failAt, kind := range map[int]string{
		0: marshal.StepClose, 1: marshal.StepMoveTab, 2: marshal.StepGroup, 3: marshal.StepGroup, 4: marshal.StepMoveGroup, 5: marshal.StepMoveGroup,
	} {
		browser := &refusing{recorder: &recorder{state: state}, left: failAt}
		plan, err := Sync(context.Background(), browser, testConfig)
		var failed marshal.StepError
		if !errors.As(err, &failed) || failed.Step != failAt || failed.Kind != kind || failed.Result.Done != failAt {
			t.Errorf("fail at %d: got %+v", failAt, err)
		}
		if !reflect.DeepEqual(plan.Steps, append([]marshal.Step{}, whole.Steps[:failAt]...)) {
			t.Errorf("fail at %d: steps %+v", failAt, plan.Steps)
		}
		if closed, grouped := min(failAt, 1), max(0, min(failAt-2, 2)); plan.Summary.Closed != closed || plan.Summary.Grouped != grouped {
			t.Errorf("fail at %d: %+v, want closed %d, grouped %d", failAt, plan.Summary, closed, grouped)
		}
		moved[failAt] = plan.Summary.Moved
	}
	// Tab 9 is moved by step 1. Step 4 puts tab 5 before the three others.
	if want := map[int]int{0: 0, 1: 0, 2: 1, 3: 1, 4: 1, 5: 5}; !reflect.DeepEqual(moved, want) {
		t.Errorf("moved %v, want %v", moved, want)
	}
	if whole.Summary.Moved != Build(state, testConfig).Summary.Moved {
		t.Errorf("sync counts %+v, the plan %+v", whole.Summary, Build(state, testConfig).Summary)
	}
}

func TestSecondSyncHasNothingToDo(t *testing.T) {
	for seed := range uint64(500) {
		state := randomState(newRandom(seed))
		for _, protection := range []string{Strict, Relaxed} {
			cfg := protecting(protection)
			browser := &recorder{state: state}
			plan, err := Sync(context.Background(), Guard(browser, cfg), cfg)
			if err != nil {
				t.Fatalf("seed %d, %s: %v", seed, protection, err)
			}
			if closed := len(state.Tabs) - len(browser.state.Tabs); plan.Summary.Closed != closed {
				t.Fatalf("seed %d, %s: summary %+v, but %d tabs were closed", seed, protection, plan.Summary, closed)
			}
			if got := Build(browser.state, cfg); len(got.Steps) != 0 {
				t.Fatalf("seed %d, %s: a second sync has work: %+v", seed, protection, got.Steps)
			}
		}
	}
}
