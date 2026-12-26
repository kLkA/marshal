package marshal

import (
	"encoding/json"
	"slices"
	"testing"
)

func TestStepWireFormat(t *testing.T) {
	tests := []struct {
		name string
		step Step
		want string
	}{
		{"close", CloseStep([]int{4, 5}), `{"kind":"close","window_id":0,"group_id":-1,"tab_ids":[4,5],"index":0}`},
		{"group", GroupStep(1, NoGroup, "PR", "blue", []int{7}), `{"kind":"group","window_id":1,"group_id":-1,"title":"PR","color":"blue","tab_ids":[7],"index":0}`},
		{"move tab", MoveTabStep(7, 3), `{"kind":"move_tab","window_id":0,"group_id":-1,"tab_ids":[7],"index":3}`},
		{"reload", ReloadStep([]int{4}), `{"kind":"reload","window_id":0,"group_id":-1,"tab_ids":[4],"index":0}`},
		{"unpin", UnpinStep([]int{4}), `{"kind":"unpin","window_id":0,"group_id":-1,"tab_ids":[4],"index":0}`},
		{"move group", MoveGroupStep(1, 9, 2), `{"kind":"move_group","window_id":1,"group_id":9,"index":2}`},
		{"open", OpenStep(1, GroupOfStep(0), "PR", "blue", "https://example.com"), `{"kind":"open","window_id":1,"group_id":-2,"title":"PR","color":"blue","index":0,"url":"https://example.com"}`},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got, err := json.Marshal(test.step)
			if err != nil {
				t.Fatal(err)
			}
			if string(got) != test.want {
				t.Errorf("got  %s\nwant %s", got, test.want)
			}
		})
	}
}

func TestSortedTabs(t *testing.T) {
	state := State{Tabs: []Tab{{ID: 1, WindowID: 2, Index: 0}, {ID: 2, WindowID: 1, Index: 1}, {ID: 3, WindowID: 1, Index: 0}}}
	tabs := state.SortedTabs()
	if got := []int{tabs[0].ID, tabs[1].ID, tabs[2].ID}; !slices.Equal(got, []int{3, 2, 1}) {
		t.Errorf("got %v, want [3 2 1]", got)
	}
	if state.Tabs[0].ID != 1 {
		t.Error("the state was changed")
	}
}
