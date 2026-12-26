// Package strip is a model of the tab strips of a browser. It applies steps the way the browser does.
package strip

import (
	"slices"

	"github.com/klka/marshal"
)

// Strip holds the windows of one browser profile.
type Strip struct {
	// Windows has the tabs of each window from left to right.
	Windows map[int][]marshal.Tab
	Groups  map[int]marshal.Group
	// LastWindowID is the window that had the focus last.
	LastWindowID int
	// NextTab is the id of the next opened tab. With 0 every opened tab has the id 0.
	NextTab int
	// NextGroup is the id of the next group that a step creates. With 0 the group keeps the id of
	// marshal.GroupOfStep.
	NextGroup int
	// position is the number of steps of this request, created the group of each step that made one.
	position int
	created  map[int]int
}

// New makes a model of the state.
func New(state marshal.State) *Strip {
	s := &Strip{Windows: map[int][]marshal.Tab{}, Groups: map[int]marshal.Group{}, LastWindowID: state.LastWindowID, created: map[int]int{}}
	for _, tab := range state.SortedTabs() {
		s.Windows[tab.WindowID] = append(s.Windows[tab.WindowID], tab)
	}
	for _, group := range state.Groups {
		s.Groups[group.ID] = group
	}
	return s
}

// WindowIDs returns the ids of the windows in ascending order.
func (s *Strip) WindowIDs() []int {
	ids := make([]int, 0, len(s.Windows))
	for id := range s.Windows {
		ids = append(ids, id)
	}
	slices.Sort(ids)
	return ids
}

// Tab finds a tab.
func (s *Strip) Tab(id int) (marshal.Tab, bool) {
	for _, tabs := range s.Windows {
		for _, tab := range tabs {
			if tab.ID == id {
				return tab, true
			}
		}
	}
	return marshal.Tab{}, false
}

// Title is the title of a group; it is empty for an unknown id.
func (s *Strip) Title(groupID int) string { return s.Groups[groupID].Title }

// NewRequest starts to count the steps again.
func (s *Strip) NewRequest() {
	s.position = 0
	s.created = map[int]int{}
}

// HasGroup reports whether a step can name this group: it exists, or an earlier step of the request made it.
func (s *Strip) HasGroup(id int) bool {
	_, made := s.created[id]
	_, exists := s.Groups[id]
	return made || exists && id > marshal.NoGroup
}

// Apply executes the next step of the request. It ignores tabs that do not exist.
func (s *Strip) Apply(step marshal.Step) {
	defer func() { s.position++ }()
	if id, found := s.created[step.GroupID]; found {
		step.GroupID = id
	}
	switch step.Kind {
	case marshal.StepClose:
		s.take(step.TabIDs)
	case marshal.StepGroup:
		s.group(step)
	case marshal.StepMoveTab:
		s.moveTab(step)
	case marshal.StepMoveGroup:
		s.moveGroup(step)
	case marshal.StepOpen:
		s.open(step)
	case marshal.StepUnpin:
		s.unpin(step)
	}
}

func (s *Strip) unpin(step marshal.Step) {
	for _, tab := range s.take(step.TabIDs) {
		tab.Pinned = false
		index := 0
		for _, other := range s.Windows[tab.WindowID] {
			if other.Pinned {
				index++
			}
		}
		s.insert(tab.WindowID, index, tab)
	}
}

// take removes tabs and returns them in the order of ids.
func (s *Strip) take(ids []int) []marshal.Tab {
	var taken []marshal.Tab
	for _, id := range ids {
		if tab, found := s.Tab(id); found {
			taken = append(taken, tab)
			s.Windows[tab.WindowID] = slices.DeleteFunc(s.Windows[tab.WindowID], func(t marshal.Tab) bool { return t.ID == id })
		}
	}
	return taken
}

// insert puts tabs at an index of a window; an index outside the window is its end.
func (s *Strip) insert(windowID, index int, tabs ...marshal.Tab) {
	for i := range tabs {
		tabs[i].WindowID = windowID
	}
	if index < 0 || index > len(s.Windows[windowID]) {
		index = len(s.Windows[windowID])
	}
	s.Windows[windowID] = slices.Insert(s.Windows[windowID], index, tabs...)
}

// group puts tabs into a group. The browser keeps the order of the strip and not the order of the ids: the tabs
// that stand on the left of the group join on its left side, all others on its right side. A new group stands
// where its leftmost tab stands, or behind the group that this tab leaves.
func (s *Strip) group(step marshal.Step) {
	groupID, windowID := step.GroupID, step.WindowID
	if groupID != marshal.NoGroup {
		windowID = s.Groups[groupID].WindowID
	}
	var left, right []int
	passed := groupID == marshal.NoGroup
	for _, tab := range s.Windows[windowID] {
		passed = passed || tab.GroupID == groupID
		switch {
		case !slices.Contains(step.TabIDs, tab.ID):
		case passed:
			right = append(right, tab.ID)
		default:
			left = append(left, tab.ID)
		}
	}
	index := len(s.Windows[windowID])
	if groupID == marshal.NoGroup {
		index = s.placeOfNewGroup(windowID, right)
	}
	for _, id := range step.TabIDs {
		if tab, found := s.Tab(id); found && tab.WindowID != windowID {
			right = append(right, id)
		}
	}
	if groupID == marshal.NoGroup {
		groupID = s.newGroup(windowID, step.Title, step.Color)
	}
	first, last := s.take(left), s.take(right)
	for _, tabs := range [][]marshal.Tab{first, last} {
		for i := range tabs {
			tabs[i].GroupID = groupID
		}
	}
	start, end := index, index
	if at := slices.IndexFunc(s.Windows[windowID], func(tab marshal.Tab) bool { return tab.GroupID == groupID }); at >= 0 {
		start, end = at, at
		for end < len(s.Windows[windowID]) && s.Windows[windowID][end].GroupID == groupID {
			end++
		}
	}
	s.insert(windowID, end, last...)
	s.insert(windowID, start, first...)
}

// placeOfNewGroup is the index after ids, which are in the order of the strip, are taken out.
func (s *Strip) placeOfNewGroup(windowID int, ids []int) int {
	tabs := s.Windows[windowID]
	if len(ids) == 0 {
		return len(tabs)
	}
	first := slices.IndexFunc(tabs, func(tab marshal.Tab) bool { return tab.ID == ids[0] })
	end := first + 1
	for end < len(tabs) && tabs[first].GroupID != marshal.NoGroup && tabs[end].GroupID == tabs[first].GroupID {
		end++
	}
	index := 0
	for _, tab := range tabs[:end] {
		if !slices.Contains(ids, tab.ID) {
			index++
		}
	}
	return index
}

func (s *Strip) newGroup(windowID int, title, color string) int {
	id := marshal.GroupOfStep(s.position)
	if s.NextGroup > 0 {
		id = s.NextGroup
		s.NextGroup++
	}
	s.created[marshal.GroupOfStep(s.position)] = id
	s.Groups[id] = marshal.Group{ID: id, WindowID: windowID, Title: title, Color: color}
	return id
}

func (s *Strip) moveTab(step marshal.Step) {
	taken := s.take(step.TabIDs)
	if len(taken) == 0 {
		return
	}
	tab := taken[0]
	windowID := step.WindowID
	if windowID == 0 {
		windowID = tab.WindowID
	}
	tabs := s.Windows[windowID]
	index := step.Index
	if index < 0 || index > len(tabs) {
		index = len(tabs)
	}
	// The pinned tabs stand together on the left, and the browser corrects an index that breaks this.
	pinned := 0
	for pinned < len(tabs) && tabs[pinned].Pinned {
		pinned++
	}
	if tab.Pinned {
		index = min(index, pinned)
	} else {
		index = max(index, pinned)
	}
	left, right := marshal.NoGroup, marshal.NoGroup
	if index > 0 {
		left = tabs[index-1].GroupID
	}
	if index < len(tabs) {
		right = tabs[index].GroupID
	}
	alone := !slices.ContainsFunc(tabs, func(t marshal.Tab) bool { return t.GroupID == tab.GroupID })
	switch {
	case left == right && left != marshal.NoGroup:
		tab.GroupID = left
	case tab.GroupID == left || tab.GroupID == right || alone && windowID == tab.WindowID:
	default:
		tab.GroupID = marshal.NoGroup
	}
	s.insert(windowID, index, tab)
}

func (s *Strip) moveGroup(step marshal.Step) {
	windowID := s.Groups[step.GroupID].WindowID
	var ids []int
	for _, tab := range s.Windows[windowID] {
		if tab.GroupID == step.GroupID {
			ids = append(ids, tab.ID)
		}
	}
	s.insert(windowID, step.Index, s.take(ids)...)
}

// State returns the model as the state of a browser.
func (s *Strip) State() marshal.State {
	state := marshal.State{LastWindowID: s.LastWindowID, Tabs: []marshal.Tab{}, Groups: []marshal.Group{}}
	seen := map[int]bool{marshal.NoGroup: true}
	for _, windowID := range s.WindowIDs() {
		for i, tab := range s.Windows[windowID] {
			tab.Index = i
			state.Tabs = append(state.Tabs, tab)
			if !seen[tab.GroupID] {
				seen[tab.GroupID] = true
				state.Groups = append(state.Groups, s.Groups[tab.GroupID])
			}
		}
	}
	return state
}

// open adds a tab at the end of its group, or at the end of the window, in a new group when it has a title.
func (s *Strip) open(step marshal.Step) {
	tab := marshal.Tab{ID: s.NextTab, URL: step.URL, GroupID: step.GroupID}
	if s.NextTab > 0 {
		s.NextTab++
	}
	windowID, index := step.WindowID, -1
	switch {
	case step.GroupID == marshal.NoGroup && step.Title == "":
	case step.GroupID == marshal.NoGroup:
		tab.GroupID = s.newGroup(windowID, step.Title, step.Color)
	default:
		windowID = s.Groups[step.GroupID].WindowID
		for i, other := range s.Windows[windowID] {
			if other.GroupID == step.GroupID {
				index = i + 1
			}
		}
	}
	s.insert(windowID, index, tab)
}
