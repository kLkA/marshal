package rules_test

import (
	"fmt"

	"github.com/klka/marshal"
	"github.com/klka/marshal/rules"
)

func ExampleBuild() {
	cfg := rules.Config{
		Protected: []string{"keep:"},
		Groups:    []rules.GroupRule{{Name: "Docs", Color: "green", Match: []string{"docs.example.com/**"}}},
	}
	state := marshal.State{Tabs: []marshal.Tab{
		{ID: 1, WindowID: 1, Index: 0, GroupID: marshal.NoGroup, URL: "https://news.example.com/today"},
		{ID: 2, WindowID: 1, Index: 1, GroupID: marshal.NoGroup, URL: "https://docs.example.com/guide"},
		{ID: 3, WindowID: 1, Index: 2, GroupID: marshal.NoGroup, URL: "https://docs.example.com/guide#install"},
	}}

	plan := rules.Build(state, cfg)

	fmt.Println(plan.Summary)
	for _, step := range plan.Steps {
		fmt.Printf("%s %v %q\n", step.Kind, step.TabIDs, step.Title)
	}
	// Output:
	// closed 1, grouped 1, moved 2
	// close [3] ""
	// group [2] "Docs"
	// move_group [] ""
}
