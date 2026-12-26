package marshal

import (
	"cmp"
	"encoding/json"
	"slices"
)

// Version is the version of the messages between the program, the host and the extension. Raise it here
// and in the extension when parts from before and after a change do not work together.
const Version = 2

// The operations of the extension.
const (
	OpHello = "hello"
	OpState = "state"
	OpApply = "apply"
)

// The kinds of steps.
const (
	StepClose     = "close"
	StepGroup     = "group"
	StepMoveTab   = "move_tab"
	StepMoveGroup = "move_group"
	StepReload    = "reload"
	StepUnpin     = "unpin"
	StepOpen      = "open"
)

// NoGroup is the group id that Chrome gives to a tab without a group.
const NoGroup = -1

// GroupOfStep is the group id for the group that an earlier step of the same request creates. The step is
// named by its position in the request. The browser gives the real id only when the step runs.
func GroupOfStep(position int) int { return NoGroup - 1 - position }

// The codes of a failed request.
const (
	// CodeUnknownOp says that the extension or the host does not have the operation.
	CodeUnknownOp = "unknown_op"
	// CodeBadRequest says that the request is not valid JSON or has no id.
	CodeBadRequest = "bad_request"
	// CodeStepFailed says that a step of OpApply failed. Response.Result is a Result.
	CodeStepFailed = "step_failed"
	// CodeTooLarge says that the request is over MaxRequest.
	CodeTooLarge = "too_large"
	// CodeTimedOut says that the extension did not answer the host.
	CodeTimedOut = "timed_out"
	// CodeFailed is every other error.
	CodeFailed = "failed"
)

// Request goes to the extension.
type Request struct {
	ID   string          `json:"id"`
	Op   string          `json:"op"`
	Args json.RawMessage `json:"args,omitempty"`
}

// Response is the answer to the request with the same id.
type Response struct {
	ID     string          `json:"id"`
	OK     bool            `json:"ok"`
	Result json.RawMessage `json:"result,omitempty"`
	// Code and Error describe a failure: Code for programs, Error for people.
	Code  string `json:"code,omitempty"`
	Error string `json:"error,omitempty"`
}

// Hello is the answer to OpHello.
type Hello struct {
	// Protocol is 0 when the extension does not know OpHello.
	Protocol int `json:"protocol"`
	// HostProtocol is added by the host.
	HostProtocol int `json:"host_protocol"`
	// SameID is set by the host when another running profile has the same id.
	SameID bool `json:"same_id,omitempty"`
	// Instance is the id of the profile, which the extension makes on its first run.
	Instance string `json:"instance"`
	// Name is what the person wrote in the options page of the extension. It can be empty.
	Name    string `json:"name"`
	Browser string `json:"browser"`
}

// Tab is one tab of a normal window.
type Tab struct {
	ID       int    `json:"id"`
	WindowID int    `json:"window_id"`
	Index    int    `json:"index"`
	GroupID  int    `json:"group_id"`
	URL      string `json:"url"`
	Title    string `json:"title"`
	Pinned   bool   `json:"pinned"`
	Active   bool   `json:"active"`
}

// Group is a tab group.
type Group struct {
	ID       int    `json:"id"`
	WindowID int    `json:"window_id"`
	Title    string `json:"title"`
	Color    string `json:"color"`
}

// State is what the extension reads from the browser.
type State struct {
	Tabs   []Tab   `json:"tabs"`
	Groups []Group `json:"groups"`
	// LastWindowID is the normal window that had the focus last. It is 0 when no window is open.
	LastWindowID int `json:"last_window_id"`
}

// Step is one change. The functions with a name that ends in Step make the valid ones.
type Step struct {
	Kind     string `json:"kind"`
	WindowID int    `json:"window_id"`
	GroupID  int    `json:"group_id"`
	Title    string `json:"title,omitempty"`
	Color    string `json:"color,omitempty"`
	TabIDs   []int  `json:"tab_ids,omitempty"`
	Index    int    `json:"index"`
	URL      string `json:"url,omitempty"`
}

// Result says what a list of steps did.
type Result struct {
	// Done is the number of steps that the browser executed.
	Done int `json:"done"`
	// Opened names the tabs that the open steps created, in the order of the steps.
	Opened []OpenedTab `json:"opened,omitempty"`
}

// OpenedTab is a tab that an open step created.
type OpenedTab struct {
	// Step is the position of the open step in the request.
	Step  int `json:"step"`
	TabID int `json:"tab_id"`
}

// ApplyArgs are the arguments of OpApply.
type ApplyArgs struct {
	Steps []Step `json:"steps"`
}

// CloseStep closes tabs.
func CloseStep(tabIDs []int) Step {
	return Step{Kind: StepClose, GroupID: NoGroup, TabIDs: tabIDs}
}

// GroupStep puts tabs into the group with this id, or with NoGroup into a new group of the window. The
// title and the color are for a new group.
func GroupStep(windowID, groupID int, title, color string, tabIDs []int) Step {
	return Step{Kind: StepGroup, WindowID: windowID, GroupID: groupID, Title: title, Color: color, TabIDs: tabIDs}
}

// MoveTabStep moves a tab in its window; the index -1 is the end.
func MoveTabStep(tabID, index int) Step {
	return Step{Kind: StepMoveTab, GroupID: NoGroup, TabIDs: []int{tabID}, Index: index}
}

// MoveTabToWindowStep moves a tab to the end of another window.
func MoveTabToWindowStep(tabID, windowID int) Step {
	return Step{Kind: StepMoveTab, WindowID: windowID, GroupID: NoGroup, TabIDs: []int{tabID}, Index: -1}
}

// MoveGroupStep moves a group so that its first tab stands at index; the index -1 is the end. The id can
// come from GroupOfStep.
func MoveGroupStep(windowID, groupID, index int) Step {
	return Step{Kind: StepMoveGroup, WindowID: windowID, GroupID: groupID, Index: index}
}

// ReloadStep reloads tabs.
func ReloadStep(tabIDs []int) Step {
	return Step{Kind: StepReload, GroupID: NoGroup, TabIDs: tabIDs}
}

// UnpinStep unpins tabs.
func UnpinStep(tabIDs []int) Step {
	return Step{Kind: StepUnpin, GroupID: NoGroup, TabIDs: tabIDs}
}

// SortedTabs returns the tabs by window and index.
func (s State) SortedTabs() []Tab {
	return slices.SortedFunc(slices.Values(s.Tabs), func(a, b Tab) int {
		return cmp.Or(cmp.Compare(a.WindowID, b.WindowID), cmp.Compare(a.Index, b.Index))
	})
}

// OpenStep opens url in a background tab at the end of the group with this id, which can come from
// GroupOfStep, or with NoGroup in a new collapsed group at the end of the window. The title and the color are
// for a new group. With NoGroup and an empty title the tab stands at the end of the window without a group. The browser never looks for a group by its title: two groups can have the same one.
func OpenStep(windowID, groupID int, title, color, url string) Step {
	return Step{Kind: StepOpen, WindowID: windowID, GroupID: groupID, Title: title, Color: color, URL: url}
}
