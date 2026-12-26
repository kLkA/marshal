package browsertest

import (
	"encoding/json"
	"os"
	"reflect"
	"strconv"
	"testing"

	"github.com/klka/marshal"
)

// Case is one entry of test/strip_cases.json: a tab strip, the steps and the tab strip after them. The model
// of the program, the extension and a real browser are tested with the same cases.
type Case struct {
	Name   string          `json:"name"`
	Before Layout          `json:"before"`
	Steps  []marshal.Step  `json:"steps"`
	After  Layout          `json:"after"`
	Error  *marshal.Result `json:"error,omitempty"`
}

// Layout has the items of each window from left to right.
type Layout map[string][]item

// item is written as a number for a tab, as {"pinned": 1}, or as {"group": 7, "title": "Work", "tabs": [2, 3]}.
type item struct {
	Tab    int
	Pinned bool
	Group  int
	Title  string
	Tabs   []int
}

type itemJSON struct {
	Pinned int    `json:"pinned,omitempty"`
	Group  int    `json:"group,omitempty"`
	Title  string `json:"title,omitempty"`
	Tabs   []int  `json:"tabs,omitempty"`
}

// UnmarshalJSON reads one of the three forms.
func (i *item) UnmarshalJSON(data []byte) error {
	if json.Unmarshal(data, &i.Tab) == nil {
		return nil
	}
	var form itemJSON
	if err := json.Unmarshal(data, &form); err != nil {
		return err
	}
	*i = item{Tab: form.Pinned, Pinned: form.Pinned != 0, Group: form.Group, Title: form.Title, Tabs: form.Tabs}
	return nil
}

// MarshalJSON writes one of the three forms.
func (i item) MarshalJSON() ([]byte, error) {
	switch {
	case i.Group != 0:
		return json.Marshal(itemJSON{Group: i.Group, Title: i.Title, Tabs: i.Tabs})
	case i.Pinned:
		return json.Marshal(itemJSON{Pinned: i.Tab})
	}
	return json.Marshal(i.Tab)
}

// State makes the state of a browser.
func (l Layout) State(t *testing.T) marshal.State {
	t.Helper()
	state := marshal.State{LastWindowID: 1}
	for name, items := range l {
		windowID, err := strconv.Atoi(name)
		if err != nil {
			t.Fatal(err)
		}
		index := 0
		add := func(id, group int, pinned bool) {
			state.Tabs = append(state.Tabs, marshal.Tab{ID: id, WindowID: windowID, Index: index, GroupID: group, Pinned: pinned})
			index++
		}
		for _, item := range items {
			if item.Group == 0 {
				add(item.Tab, marshal.NoGroup, item.Pinned)
				continue
			}
			state.Groups = append(state.Groups, marshal.Group{ID: item.Group, WindowID: windowID, Title: item.Title})
			for _, id := range item.Tabs {
				add(id, item.Group, false)
			}
		}
	}
	return state
}

// LayoutOf describes a state.
func LayoutOf(state marshal.State) Layout {
	titles := map[int]string{}
	for _, group := range state.Groups {
		titles[group.ID] = group.Title
	}
	layout := Layout{}
	for _, tab := range state.SortedTabs() {
		name := strconv.Itoa(tab.WindowID)
		items := layout[name]
		switch last := len(items) - 1; {
		case tab.GroupID == marshal.NoGroup:
			items = append(items, item{Tab: tab.ID, Pinned: tab.Pinned})
		case last >= 0 && items[last].Group == tab.GroupID:
			items[last].Tabs = append(items[last].Tabs, tab.ID)
		default:
			items = append(items, item{Group: tab.GroupID, Title: titles[tab.GroupID], Tabs: []int{tab.ID}})
		}
		layout[name] = items
	}
	return layout
}

// Compare fails the test when the layout or the partial result differ from the case.
func (c Case) Compare(t *testing.T, after Layout, failed *marshal.Result) {
	t.Helper()
	if !reflect.DeepEqual(after, c.After) {
		got, _ := json.Marshal(after)
		want, _ := json.Marshal(c.After)
		t.Errorf("got  %s\nwant %s", got, want)
	}
	if (failed == nil) != (c.Error == nil) || failed != nil && (failed.Done != c.Error.Done || len(failed.Opened) != len(c.Error.Opened)) {
		t.Errorf("got the failure %+v, want %+v", failed, c.Error)
	}
}

// Cases reads the file.
func Cases(t *testing.T, path string) []Case {
	t.Helper()
	content, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var cases []Case
	if err := json.Unmarshal(content, &cases); err != nil {
		t.Fatal(err)
	}
	return cases
}
