package rules

import (
	"context"
	"fmt"
	"slices"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/strip"
)

// ProtectedError says that a step would change a protected group. No step of the request was sent.
type ProtectedError struct {
	Step  string
	Group string
}

func (e ProtectedError) Error() string {
	return fmt.Sprintf("the step %q would touch the protected group %q, nothing was changed", e.Step, e.Group)
}

// Check returns a ProtectedError when one of the steps would touch a protected group of the state: close,
// move or reload one of its tabs, take a tab out, add a tab, or move the group.
// With the relaxed protection it allows every step.
func (c Config) Check(state marshal.State, steps []marshal.Step) error {
	if c.Protection == Relaxed {
		return nil
	}
	model := strip.New(state)
	protected := map[int]bool{}
	for _, group := range state.Groups {
		if c.isProtected(group.Title) {
			protected[group.ID] = true
		}
	}
	if len(protected) == 0 {
		return nil
	}
	before := members(model, protected)
	for _, step := range steps {
		if step.Kind == marshal.StepMoveGroup && protected[step.GroupID] {
			return ProtectedError{Step: step.Kind, Group: model.Title(step.GroupID)}
		}
		for _, id := range step.TabIDs {
			if tab, found := model.Tab(id); found && protected[tab.GroupID] {
				return ProtectedError{Step: step.Kind, Group: model.Title(tab.GroupID)}
			}
		}
		model.Apply(step)
		after := members(model, protected)
		for id := range protected {
			if !slices.Equal(before[id], after[id]) {
				return ProtectedError{Step: step.Kind, Group: model.Title(id)}
			}
		}
	}
	return nil
}

func members(model *strip.Strip, groups map[int]bool) map[int][]int {
	found := map[int][]int{}
	for _, windowID := range model.WindowIDs() {
		for _, tab := range model.Windows[windowID] {
			if groups[tab.GroupID] {
				found[tab.GroupID] = append(found[tab.GroupID], tab.ID)
			}
		}
	}
	return found
}

type guard struct {
	marshal.Browser
	cfg Config
}

// Guard returns a browser that refuses, with a ProtectedError, a request that would touch a protected
// group. It reads the state again before each request.
func Guard(browser marshal.Browser, cfg Config) marshal.Browser {
	return guard{Browser: browser, cfg: cfg}
}

func (g guard) Apply(ctx context.Context, steps []marshal.Step) (marshal.Result, error) {
	state, err := g.State(ctx)
	if err != nil {
		return marshal.Result{}, err
	}
	if err := g.cfg.Check(state, steps); err != nil {
		return marshal.Result{}, err
	}
	return g.Browser.Apply(ctx, steps)
}
