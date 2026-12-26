// This program prints the plan of a rules file and applies it. The README shows the same code.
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
