// Package marshal reads and changes the tabs and tab groups of a running browser.
//
// The browser runs the marshal extension, and the extension talks to the marshal program. Connect finds
// the running browser profiles through a Transport and returns a Client for one of them. State reads the
// tabs, Apply executes steps. The package rules plans steps from a rules file and guards protected groups.
//
// The command marshal uses only this package and the package rules to work with the browser.
package marshal
