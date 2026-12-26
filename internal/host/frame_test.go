package host

import (
	"bytes"
	"errors"
	"testing"

	"github.com/klka/marshal"
)

func TestFrameRoundTrip(t *testing.T) {
	var buffer bytes.Buffer
	if err := WriteFrame(&buffer, []byte(`{"id":"1"}`)); err != nil {
		t.Fatal(err)
	}
	if err := WriteFrame(&buffer, []byte(`{"id":"2"}`)); err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{`{"id":"1"}`, `{"id":"2"}`} {
		got, err := ReadFrame(&buffer)
		if err != nil || string(got) != want {
			t.Errorf("got %q, %v, want %q", got, err, want)
		}
	}
}

func TestWriteFrameRejectsLargePayload(t *testing.T) {
	var buffer bytes.Buffer
	err := WriteFrame(&buffer, make([]byte, marshal.MaxRequest+1))
	if !errors.Is(err, marshal.ErrTooLarge) {
		t.Errorf("got %v, want marshal.ErrTooLarge", err)
	}
	if buffer.Len() != 0 {
		t.Error("a rejected frame must write nothing")
	}
}

func FuzzReadFrame(f *testing.F) {
	for _, seed := range []string{"", "\x01", "\x02\x00\x00\x00{}", "\xff\xff\xff\xff", "\x05\x00\x00\x00{}"} {
		f.Add([]byte(seed))
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		payload, err := ReadFrame(bytes.NewReader(data))
		if err != nil {
			return
		}
		if len(payload) > len(data) {
			t.Fatalf("%d bytes from %d", len(payload), len(data))
		}
		var again bytes.Buffer
		if err := WriteFrame(&again, payload); err != nil && !errors.Is(err, marshal.ErrTooLarge) {
			t.Fatal(err)
		} else if err == nil && !bytes.HasPrefix(data, again.Bytes()) {
			t.Fatalf("read %q, wrote %q", data, again.Bytes())
		}
	})
}
