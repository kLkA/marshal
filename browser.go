package marshal

import "context"

// Browser is one browser profile that can be read and changed. Client is the one of this package. Another
// kind of browser can be added as another implementation.
type Browser interface {
	State(ctx context.Context) (State, error)
	// Apply executes the steps in order and stops at the first one that fails. The error should then be a
	// StepError, so that the caller knows what was done.
	Apply(ctx context.Context, steps []Step) (Result, error)
}
