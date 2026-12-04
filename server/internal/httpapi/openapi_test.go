package httpapi

import (
	"bufio"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

// specOperations reads "METHOD /path" pairs from api/openapi.yaml with a small
// line scanner (path keys are indented 2 spaces, methods 4).
func specOperations(t *testing.T) map[string]bool {
	t.Helper()
	_, file, _, _ := runtime.Caller(0)
	f, err := os.Open(filepath.Join(filepath.Dir(file), "../../api/openapi.yaml"))
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	ops := map[string]bool{}
	inPaths, current := false, ""
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		line := sc.Text()
		switch {
		case line == "paths:":
			inPaths = true
		case inPaths && line != "" && !strings.HasPrefix(line, " "):
			inPaths = false
		case inPaths && strings.HasPrefix(line, "  /") && strings.HasSuffix(line, ":"):
			current = strings.TrimSuffix(strings.TrimSpace(line), ":")
		case inPaths && current != "" && strings.HasPrefix(line, "    ") && !strings.HasPrefix(line, "     "):
			m := strings.TrimSuffix(strings.TrimSpace(line), ":")
			switch m {
			case "get", "post", "put", "patch", "delete":
				ops[strings.ToUpper(m)+" "+current] = true
			}
		}
	}
	return ops
}

// TestOpenAPICoversRoutes keeps api/openapi.yaml and the route table in sync.
func TestOpenAPICoversRoutes(t *testing.T) {
	spec := specOperations(t)
	served := map[string]bool{}
	for _, r := range routes {
		key := r.method + " " + strings.ReplaceAll(r.pattern, "...}", "}")
		served[key] = true
		if !spec[key] {
			t.Errorf("route %s is not documented in api/openapi.yaml", key)
		}
	}
	for key := range spec {
		if !served[key] {
			t.Errorf("api/openapi.yaml documents %s, which the server doesn't serve", key)
		}
	}
}
