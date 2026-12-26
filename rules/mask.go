package rules

import (
	"errors"
	"fmt"
	"net/url"
	"path"
	"regexp"
	"strings"
)

const (
	segmentSeparator = "/"
	anySegments      = "**"
	schemeSeparator  = "://"
	portSeparator    = ":"
)

var maskEscaper = strings.NewReplacer(`*`, `\*`, `?`, `\?`, `[`, `\[`, `]`, `\]`, `\`, `\\`)

// One or more codes in a row, because a letter can need several bytes.
var percentCode = regexp.MustCompile(`%[0-9A-Fa-f]{2}(?:%[89A-Fa-f][0-9A-Fa-f])*`)

// Mask is a checked URL mask: host and path, with * for one segment and ** for any number of segments. A host
// without a port fits every port. The path is compared decoded: a space fits %20.
type Mask struct{ text string }

// ParseMask checks a mask.
func ParseMask(text string) (Mask, error) {
	cleaned, err := cleanMask(text)
	return Mask{cleaned}, err
}

// Matches reports whether the host and the path of the URL fit the mask.
func (m Mask) Matches(rawURL string) bool { return matchMask(m.text, rawURL) }

func matchMask(mask, rawURL string) bool {
	target, ok := urlSegments(rawURL)
	if !ok {
		return false
	}
	pattern := strings.Split(mask, segmentSeparator)
	if !strings.Contains(pattern[0], portSeparator) {
		target[0], _, _ = strings.Cut(target[0], portSeparator)
	}
	for i := range pattern {
		if i > 0 {
			pattern[i] = decodeMask(pattern[i])
		}
	}
	return matchSegments(pattern, target)
}

func urlSegments(rawURL string) ([]string, bool) {
	parsed, err := url.Parse(rawURL)
	if err != nil || parsed.Host == "" {
		return nil, false
	}
	segments := []string{strings.ToLower(parsed.Host)}
	if trimmed := strings.Trim(parsed.EscapedPath(), segmentSeparator); trimmed != "" {
		for segment := range strings.SplitSeq(trimmed, segmentSeparator) {
			segments = append(segments, decodeSegment(segment))
		}
	}
	return segments, true
}

// decodeSegment turns %20 into a space and so on. A decoded slash stays %2F, because it does not split the path.
func decodeSegment(segment string) string {
	decoded, err := url.PathUnescape(segment)
	if err != nil {
		return segment
	}
	return strings.ReplaceAll(decoded, segmentSeparator, "%2F")
}

// decodeMask decodes a segment of a mask, so that a path can be copied from the browser. A decoded character
// that has a meaning in a mask is taken as it is.
func decodeMask(segment string) string {
	return percentCode.ReplaceAllStringFunc(segment, func(code string) string {
		return maskEscaper.Replace(decodeSegment(code))
	})
}

// matchSegments goes back only to the last "**" when a segment does not fit. An earlier one can take no
// segment that the last one cannot take.
func matchSegments(pattern, target []string) bool {
	p, t := 0, 0
	stars, taken := -1, 0 // the place of the last "**", and the first segment after what it took
	for t < len(target) {
		if p < len(pattern) && pattern[p] == anySegments {
			stars, taken = p, t
			p++
			continue
		}
		if p < len(pattern) {
			if ok, err := path.Match(pattern[p], target[t]); err == nil && ok {
				p, t = p+1, t+1
				continue
			}
		}
		if stars < 0 {
			return false
		}
		taken++
		p, t = stars+1, taken
	}
	for p < len(pattern) && pattern[p] == anySegments {
		p++
	}
	return p == len(pattern)
}

func cleanMask(mask string) (string, error) {
	if strings.Contains(mask, schemeSeparator) {
		return "", fmt.Errorf("mask %q must not carry a scheme, remove everything up to \"://\"", mask)
	}
	cleaned := strings.Trim(mask, segmentSeparator)
	if cleaned == "" {
		return "", errors.New("a mask is empty")
	}
	segments := strings.Split(cleaned, segmentSeparator)
	segments[0] = strings.ToLower(segments[0])
	if strings.Contains(segments[0], "::") {
		return "", fmt.Errorf("mask %q: an IPv6 address is not supported", mask)
	}
	for _, segment := range segments {
		if _, err := path.Match(segment, ""); err != nil {
			return "", fmt.Errorf("mask %q: %w", mask, err)
		}
	}
	return strings.Join(segments, segmentSeparator), nil
}
