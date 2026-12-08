// SPDX-License-Identifier: MIT

// Command `tersely-vale-ffi` exports the batch entry points of Vale as a C archive for Rust.
package main

/*
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
*/
import "C"
import (
	"fmt"
	"math"
	"runtime/debug"
	"sync"
	"sync/atomic"
	"unsafe"

	"github.com/vale-cli/vale/v3/internal/lint"
)

var (
	sessionMu   sync.Mutex
	sessions    = map[uint64]*lint.TerselySession{}
	nextSession atomic.Uint64
)

func main() {}

func clearOut(outPtr **C.char, outLen *C.size_t, errPtr **C.char, errLen *C.size_t) {
	if outPtr != nil {
		*outPtr = nil
	}
	if outLen != nil {
		*outLen = 0
	}
	if errPtr != nil {
		*errPtr = nil
	}
	if errLen != nil {
		*errLen = 0
	}
}

func writeBytes(data []byte, ptr **C.char, length *C.size_t) {
	if ptr == nil || length == nil {
		return
	}
	if len(data) == 0 {
		*ptr = nil
		*length = 0
		return
	}
	*ptr = (*C.char)(C.CBytes(data))
	*length = C.size_t(len(data))
}

func readBytes(ptr *C.char, length C.size_t) ([]byte, error) {
	if ptr == nil || length == 0 {
		return nil, nil
	}
	if uint64(length) > math.MaxInt32 {
		return nil, fmt.Errorf("input length %d exceeds C int range", length)
	}
	return C.GoBytes(unsafe.Pointer(ptr), C.int(length)), nil
}

func readString(ptr *C.char, length C.size_t) (string, error) {
	if ptr == nil || length == 0 {
		return "", nil
	}
	if uint64(length) > math.MaxInt32 {
		return "", fmt.Errorf("input length %d exceeds C int range", length)
	}
	return C.GoStringN(ptr, C.int(length)), nil
}

//export tersely_vale_read
func tersely_vale_read(
	configPtr *C.char,
	configLen C.size_t,
	docsPtr *C.char,
	docsLen C.size_t,
	outPtr **C.char,
	outLen *C.size_t,
	errPtr **C.char,
	errLen *C.size_t,
) C.int {
	clearOut(outPtr, outLen, errPtr, errLen)
	iniPath, err := readString(configPtr, configLen)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	docsJSON, err := readBytes(docsPtr, docsLen)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	out, err := lint.TerselyBatch(iniPath, docsJSON)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	writeBytes(out, outPtr, outLen)
	return 0
}

//export tersely_vale_structure
func tersely_vale_structure(
	docsPtr *C.char,
	docsLen C.size_t,
	outPtr **C.char,
	outLen *C.size_t,
	errPtr **C.char,
	errLen *C.size_t,
) C.int {
	clearOut(outPtr, outLen, errPtr, errLen)
	docsJSON, err := readBytes(docsPtr, docsLen)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	out, err := lint.TerselyShapeBatch(docsJSON)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	writeBytes(out, outPtr, outLen)
	return 0
}

//export tersely_vale_open
func tersely_vale_open(
	configPtr *C.char,
	configLen C.size_t,
	handleOut *C.uint64_t,
	errPtr **C.char,
	errLen *C.size_t,
) C.int {
	clearOut(nil, nil, errPtr, errLen)
	if handleOut != nil {
		*handleOut = 0
	}
	iniPath, err := readString(configPtr, configLen)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	session, err := lint.NewTerselySession(iniPath)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	id := nextSession.Add(1)
	sessionMu.Lock()
	sessions[id] = session
	sessionMu.Unlock()
	if handleOut != nil {
		*handleOut = C.uint64_t(id)
	}
	return 0
}

//export tersely_vale_batch
func tersely_vale_batch(
	handle C.uint64_t,
	docsPtr *C.char,
	docsLen C.size_t,
	outPtr **C.char,
	outLen *C.size_t,
	errPtr **C.char,
	errLen *C.size_t,
) C.int {
	clearOut(outPtr, outLen, errPtr, errLen)
	sessionMu.Lock()
	session, ok := sessions[uint64(handle)]
	sessionMu.Unlock()
	if !ok {
		writeBytes([]byte(fmt.Sprintf("unknown Vale session %d", uint64(handle))), errPtr, errLen)
		return 1
	}
	docsJSON, err := readBytes(docsPtr, docsLen)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	out, err := session.ReadBatch(docsJSON)
	if err != nil {
		writeBytes([]byte(err.Error()), errPtr, errLen)
		return 1
	}
	writeBytes(out, outPtr, outLen)
	return 0
}

//export tersely_vale_close
func tersely_vale_close(handle C.uint64_t) {
	sessionMu.Lock()
	delete(sessions, uint64(handle))
	empty := len(sessions) == 0
	sessionMu.Unlock()
	if empty {
		debug.FreeOSMemory()
	}
}

//export tersely_vale_free
func tersely_vale_free(ptr *C.char) {
	if ptr != nil {
		C.free(unsafe.Pointer(ptr))
	}
}
