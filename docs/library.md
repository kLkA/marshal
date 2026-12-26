# Go library

The package `marshal` has the messages and the client, the package `rules` has the planner as pure functions
and the guard of the protected groups. This program prints the plan of a rules file and applies it:

```go
package main

import (
	"context"
	"fmt"
	"log"
	"os"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/rules"
)

func main() {
	cfg, err := rules.Load(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	sockets, err := marshal.DefaultSockets()
	if err != nil {
		log.Fatal(err)
	}
	// The empty name takes the only profile. With several, the error lists them.
	browser, err := marshal.Connect(ctx, sockets, "")
	if err != nil {
		log.Fatal(err)
	}
	state, err := browser.State(ctx)
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println("plan:", rules.Build(state, cfg).Summary)

	done, err := rules.Sync(ctx, rules.Guard(browser, cfg), cfg)
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println("done:", done.Summary)
}
```

- `Client.Apply` sends steps without a check. `rules.Guard` adds the check of the protected groups.
- When a step fails, the error is a `marshal.StepError` with the position of the step, the number of steps that are done
  and the ids of the tabs that were opened.
- A step names a group by its id. `marshal.GroupOfStep` is the id of a group that an earlier step of the request makes.
- `Connect` takes any `marshal.Transport`. [`example_test.go`](../example_test.go) has one in memory.
