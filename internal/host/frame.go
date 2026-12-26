package host

import (
	"encoding/binary"
	"fmt"
	"io"

	"github.com/klka/marshal"
)

const (
	frameHeaderSize  = 4
	maxIncomingFrame = 64 << 20
	maxRequestLine   = marshal.MaxRequest + 1
)

// ReadFrame reads one native messaging frame: four bytes with the length, then the message.
func ReadFrame(r io.Reader) ([]byte, error) {
	header := make([]byte, frameHeaderSize)
	if _, err := io.ReadFull(r, header); err != nil {
		return nil, err
	}
	size := binary.NativeEndian.Uint32(header)
	if size > maxIncomingFrame {
		return nil, fmt.Errorf("a frame of %d bytes is over the limit", size)
	}
	payload := make([]byte, size)
	if _, err := io.ReadFull(r, payload); err != nil {
		return nil, err
	}
	return payload, nil
}

// WriteFrame writes one native messaging frame.
func WriteFrame(w io.Writer, payload []byte) error {
	if len(payload) > marshal.MaxRequest {
		return marshal.ErrTooLarge
	}
	frame := binary.NativeEndian.AppendUint32(make([]byte, 0, frameHeaderSize+len(payload)), uint32(len(payload)))
	_, err := w.Write(append(frame, payload...))
	return err
}
