package marshal

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"
)

const (
	requestIDBytes = 8
	helloTimeout   = 5 * time.Second
)

var (
	// ErrNotConnected says that no browser with the extension is running.
	ErrNotConnected = errors.New("no browser with the marshal extension is connected")
	// ErrTimedOut says that the answer did not come in time. The steps may still be running.
	ErrTimedOut = errors.New("the extension did not answer in time, its steps may still be running")
	// ErrTooLarge says that a request is over the limit of native messaging. It was not sent.
	ErrTooLarge = errors.New("the request is larger than 1 MB, the browser does not accept it")
)

// StepError says that a step failed. The steps before it are done, the steps after it were not started.
type StepError struct {
	// Step is the position of the failed step in the request.
	Step int
	// Kind is the kind of the failed step.
	Kind    string
	Message string
	// Result is what was done before.
	Result Result
}

func (e StepError) Error() string {
	return fmt.Sprintf("step %d (%s) failed: %s; %d steps were done before it", e.Step, e.Kind, e.Message, e.Result.Done)
}

// RequestError is a failed request with a code that has no error value of its own.
type RequestError struct {
	Code    string
	Message string
}

func (e RequestError) Error() string { return e.Message }

// The parts that a VersionError can name.
const (
	PartExtension = "extension"
	PartHost      = "host"
)

// VersionError says that this program and a part on the side of the browser speak different versions of
// the protocol.
type VersionError struct {
	Part  string
	Found int
}

// Newer reports whether the other part is newer than this program.
func (e VersionError) Newer() bool { return e.Found > Version }

func (e VersionError) Error() string {
	age := "older"
	if e.Newer() {
		age = "newer"
	}
	return fmt.Sprintf("the marshal %s in the browser is %s than this program: it has protocol version %d, the program needs %d", e.Part, age, e.Found, Version)
}

// ProfileError says that the name does not lead to exactly one running profile.
type ProfileError struct {
	// Name is empty when the caller made no choice.
	Name    string
	Running []Profile
}

func (e ProfileError) Error() string {
	names := make([]string, len(e.Running))
	for i, profile := range e.Running {
		names[i] = fmt.Sprintf("%q (id %s)", profile.Name, profile.ID)
	}
	list := strings.Join(names, ", ")
	if e.Name == "" {
		return "several browser profiles are connected, choose one: " + list
	}
	return fmt.Sprintf("%q is not the name or id of exactly one connected profile, connected are: %s", e.Name, list)
}

// Profile is a browser profile with the extension.
type Profile struct {
	// ID stays the same until the extension is removed from the profile.
	ID string `json:"id"`
	// Name is the name from the options page of the extension, or the id.
	Name    string `json:"name"`
	Browser string `json:"browser"`
	// SameID says that this profile connected while another one with the same id was running.
	SameID bool `json:"same_id,omitempty"`
	// Problem says why this profile cannot be used. It is empty when it can.
	Problem string `json:"problem,omitempty"`
}

// SameIDError says that two running profiles have one id, because a profile folder was copied. Nobody but the
// person knows which one is the original, so the one that connected later cannot be used.
type SameIDError struct{ ID string }

func (e SameIDError) Error() string {
	return fmt.Sprintf("another running profile has the same id %s, one is a copy of the other", e.ID)
}

type candidate struct {
	Profile
	address string
	err     error
}

// Profiles lists the running profiles.
func Profiles(ctx context.Context, transport Transport) ([]Profile, error) {
	candidates, err := discover(ctx, transport)
	if err != nil {
		return nil, err
	}
	return profilesOf(candidates), nil
}

func profilesOf(candidates []candidate) []Profile {
	profiles := make([]Profile, len(candidates))
	for i, c := range candidates {
		profiles[i] = c.Profile
	}
	return profiles
}

// discover asks every address for its profile. An address that nobody serves is left out, every other
// error stays with its profile: a silent profile must not make another one look like the only one.
func discover(ctx context.Context, transport Transport) ([]candidate, error) {
	addresses, err := transport.Addresses(ctx)
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithTimeout(ctx, helloTimeout)
	defer cancel()
	found := make([]candidate, len(addresses))
	var wait sync.WaitGroup
	for i, address := range addresses {
		wait.Go(func() {
			found[i] = greet(ctx, transport, address)
		})
	}
	wait.Wait()
	found = slices.DeleteFunc(found, func(c candidate) bool { return errors.Is(c.err, ErrNotConnected) })
	slices.SortFunc(found, func(a, b candidate) int {
		return strings.Compare(a.Name+"\n"+a.ID, b.Name+"\n"+b.ID)
	})
	return found, nil
}

func greet(ctx context.Context, transport Transport, address string) candidate {
	id := strings.TrimSuffix(filepath.Base(address), socketSuffix)
	found := candidate{address: address, ID: id, Name: id}
	var hello Hello
	found.err = call(ctx, transport, address, OpHello, nil, &hello)
	if found.err == nil {
		if hello.Instance != "" {
			found.ID, found.Name = hello.Instance, hello.Instance
		}
		if hello.Name != "" {
			found.Name = hello.Name
		}
		found.Browser, found.SameID = hello.Browser, hello.SameID
		switch {
		case hello.HostProtocol != Version:
			found.err = VersionError{Part: PartHost, Found: hello.HostProtocol}
		case hello.Protocol != Version:
			found.err = VersionError{Part: PartExtension, Found: hello.Protocol}
		case hello.SameID:
			found.err = SameIDError{ID: found.ID}
		}
	}
	if found.err != nil {
		found.Problem = found.err.Error()
	}
	return found
}

// Client talks to one browser profile.
type Client struct {
	transport Transport
	address   string
	profile   Profile
}

// Connect finds the profile with this name or id. The name can be empty when only one profile is running;
// with several, Connect returns a ProfileError that lists them.
func Connect(ctx context.Context, transport Transport, name string) (*Client, error) {
	running, err := discover(ctx, transport)
	if err != nil {
		return nil, err
	}
	if len(running) == 0 {
		return nil, ErrNotConnected
	}
	chosen := running
	if name != "" {
		chosen = nil
		for _, c := range running {
			if c.Name == name || c.ID == name {
				chosen = append(chosen, c)
			}
		}
	}
	if len(chosen) != 1 {
		return nil, ProfileError{Name: name, Running: profilesOf(running)}
	}
	if chosen[0].err != nil {
		return nil, chosen[0].err
	}
	return &Client{transport: transport, address: chosen[0].address, profile: chosen[0].Profile}, nil
}

// Profile returns the profile of this client.
func (c *Client) Profile() Profile { return c.profile }

// State reads the tabs and the groups of the profile.
func (c *Client) State(ctx context.Context) (State, error) {
	var state State
	err := call(ctx, c.transport, c.address, OpState, nil, &state)
	return state, err
}

// Apply executes the steps in order and stops at the first one that fails. The error is then a StepError.
func (c *Client) Apply(ctx context.Context, steps []Step) (Result, error) {
	var result Result
	err := call(ctx, c.transport, c.address, OpApply, ApplyArgs{Steps: steps}, &result)
	var failed StepError
	if errors.As(err, &failed) && failed.Step < len(steps) {
		failed.Kind = steps[failed.Step].Kind
		return failed.Result, failed
	}
	return result, err
}

func call(ctx context.Context, transport Transport, address, op string, args, result any) error {
	request := Request{ID: newRequestID(), Op: op}
	if args != nil {
		encoded, err := json.Marshal(args)
		if err != nil {
			return err
		}
		request.Args = encoded
	}
	response, err := transport.Call(ctx, address, request)
	if err != nil {
		return err
	}
	if !response.OK {
		return failureOf(response)
	}
	return json.Unmarshal(response.Result, result)
}

func failureOf(response Response) error {
	switch response.Code {
	case CodeTimedOut:
		return ErrTimedOut
	case CodeTooLarge:
		return ErrTooLarge
	case CodeStepFailed:
		var done Result
		if err := json.Unmarshal(response.Result, &done); err != nil {
			return fmt.Errorf("%s (the answer does not say what was done: %w)", response.Error, err)
		}
		return StepError{Step: done.Done, Message: response.Error, Result: done}
	}
	return RequestError{Code: response.Code, Message: response.Error}
}

func newRequestID() string {
	raw := make([]byte, requestIDBytes)
	_, _ = rand.Read(raw)
	return hex.EncodeToString(raw)
}
