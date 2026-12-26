package rules

import (
	"strings"
	"testing"
	"time"
)

func TestMatchMask(t *testing.T) {
	const reference = "docs.example.com/**/api/reference/**"
	tests := []struct {
		mask string
		url  string
		want bool
	}{
		{reference, "https://docs.example.com/v2/en/api/reference/375", true},
		{reference, "https://docs.example.com/v2/en/api/reference/375/diffs?tab=x#discussion_1", true},
		{reference, "https://docs.example.com/v2/en/api/reference", true},
		{reference, "https://docs.example.com/v2/en/guides/1", false},
		{reference, "https://example.org/v2/api/reference/1", false},
		{"*.example.com/browse/*", "https://tracker.example.com/browse/BUG-1", true},
		{"*.example.com/browse/*", "https://tracker.example.com/browse/BUG-1/x", false},
		{"code.example.com/*", "https://code.example.com/a/b", false},
		{"code.example.com/*", "https://Code.Example.com/a/", true},
		{"code.example.com/**", "https://code.example.com", true},
		{"code.example.com/**", "about:blank", false},
		{"code.example.com/**", "", false},

		// A mask without a port fits every port.
		{"localhost/**", "http://localhost:3000/a", true},
		{"localhost/**", "http://localhost/a", true},
		{"localhost:3000/**", "http://localhost:3000/a", true},
		{"localhost:3000/**", "http://localhost:4000/a", false},
		{"localhost:3000/**", "http://localhost/a", false},
		{"localhost:*/**", "http://localhost:4000/a", true},
		{"*.example.com/**", "https://dev.example.com:8443/a", true},

		// The path is compared decoded, and a mask can be written both ways.
		{"example.com/My File/*", "https://example.com/My%20File/1", true},
		{"example.com/My%20File/*", "https://example.com/My%20File/1", true},
		{"example.com/caf\u00e9", "https://example.com/caf%C3%A9", true},
		{"example.com/caf%c3%a9", "https://example.com/caf%C3%A9", true},
		{"example.com/a", "https://example.com/%61", true},
		{"example.com/*", "https://example.com/a%2Fb", true},
		{"example.com/a%2Fb", "https://example.com/a%2Fb", true},
		{"example.com/a/b", "https://example.com/a%2Fb", false},
		{"example.com/100%", "https://example.com/100%25", true},
		{"example.com/%2A%C3%A9", "https://example.com/x%C3%A9", false},
		{"example.com/%5Bx%5D", "https://example.com/%5Bx%5D", true},
	}
	for _, test := range tests {
		if got := matchMask(test.mask, test.url); got != test.want {
			t.Errorf("matchMask(%q, %q) = %v, want %v", test.mask, test.url, got, test.want)
		}
	}
}

func TestCleanMask(t *testing.T) {
	if got, err := cleanMask("/code.example.com/**/"); err != nil || got != "code.example.com/**" {
		t.Errorf("got %q, %v", got, err)
	}
	if got, err := cleanMask("Code.Example.com/Group/**"); err != nil || got != "code.example.com/Group/**" {
		t.Errorf("got %q, %v", got, err)
	}
	for _, mask := range []string{"", "/", "https://code.example.com/**", "code.example.com/[a", "[::1]:3000/**"} {
		if _, err := cleanMask(mask); err == nil {
			t.Errorf("cleanMask(%q): want an error", mask)
		}
	}
}

// The time must not grow with a power of the number of stars.
func TestManyStarsAreFast(t *testing.T) {
	mask, err := ParseMask("example.com/" + strings.Repeat("**/a/", 12) + "end")
	if err != nil {
		t.Fatal(err)
	}
	start := time.Now()
	if mask.Matches("https://example.com/" + strings.Repeat("a/", 40)) {
		t.Error("the page has no end")
	}
	if !mask.Matches("https://example.com/" + strings.Repeat("a/", 40) + "end") {
		t.Error("the page fits")
	}
	if took := time.Since(start); took > time.Second {
		t.Errorf("it took %s", took)
	}
}

// The mask of a person and the URL of a page are both foreign text. A mask without a star fits its own page.
func FuzzMask(f *testing.F) {
	f.Add("example.com/a/b", "https://example.com/a/b")
	f.Add("*.example.com:8080/**/x-*", "http://docs.example.com:8080/a/b/x-1?q#f")
	f.Add("example.com/%2F/ä", "https://EXAMPLE.com/%2f/%C3%A4")
	f.Fuzz(func(t *testing.T, text, page string) {
		mask, err := ParseMask(text)
		if err != nil {
			return
		}
		if again, err := ParseMask(text); err != nil || again != mask {
			t.Fatalf("%q gives %v and then %v, %v", text, mask, again, err)
		}
		if all, err := ParseMask("**"); err == nil && mask.Matches(page) && !all.Matches(page) {
			t.Fatalf("%q fits %q, and ** does not", page, text)
		}
	})
}
