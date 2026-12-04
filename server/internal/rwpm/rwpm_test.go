package rwpm

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

// sampleDir is tools/sample-library/books, built by `make sample-library`.
func sampleDir(t *testing.T) string {
	t.Helper()
	_, file, _, _ := runtime.Caller(0)
	dir := filepath.Join(filepath.Dir(file), "../../../tools/sample-library/books")
	if _, err := os.Stat(dir); err != nil {
		t.Skip("sample library not built; run `make sample-library`")
	}
	return dir
}

func TestOpenEPUBAndCBZ(t *testing.T) {
	dir := sampleDir(t)
	ctx := context.Background()

	cases := []struct {
		file, title string
		minPositions int
	}{
		{"Books/george-eliot_middlemarch.epub", "Middlemarch", 500},
		{"Books/Fixtures/epub2-ncx-only.epub", "An EPUB 2 Fixture", 3},
		{"Books/Fixtures/rtl-arabic.epub", "كتاب تجريبي", 3},
	}
	for _, c := range cases {
		t.Run(c.file, func(t *testing.T) {
			p, err := Open(ctx, filepath.Join(dir, c.file))
			if err != nil {
				t.Fatal(err)
			}
			if c.title != "" && p.Manifest.Metadata.Title() != c.title {
				t.Errorf("title = %q, want %q", p.Manifest.Metadata.Title(), c.title)
			}
			if n := len(p.Positions(ctx)); n < c.minPositions {
				t.Errorf("positions = %d, want >= %d", n, c.minPositions)
			}
			if len(p.Manifest.ReadingOrder) == 0 {
				t.Error("empty reading order")
			}
		})
	}
}

func TestCBZIsRejectedNotPanicking(t *testing.T) {
	// "Sample Series 002" contains Thumbs.db, which panics go-toolkit's image parser.
	if _, err := Open(context.Background(), filepath.Join(sampleDir(t), "Comics/Sample Series/Sample Series 002.cbz")); err == nil {
		t.Fatal("expected CBZ to be rejected by the EPUB-only opener")
	}
}

func TestCorruptFileFails(t *testing.T) {
	if _, err := Open(context.Background(), filepath.Join(sampleDir(t), "Books/Fixtures/corrupt.epub")); err == nil {
		t.Fatal("expected an error for a truncated EPUB")
	}
}

func TestHandlerServesManifestAndResources(t *testing.T) {
	lib, err := NewLibrary(sampleDir(t))
	if err != nil {
		t.Fatal(err)
	}
	srv := httptest.NewServer(lib.Handler("/pubs"))
	defer srv.Close()

	res, err := http.Get(srv.URL + "/pubs/")
	if err != nil {
		t.Fatal(err)
	}
	var entries []Entry
	if err := json.NewDecoder(res.Body).Decode(&entries); err != nil {
		t.Fatal(err)
	}
	res.Body.Close()

	var mm *Entry
	for i := range entries {
		if strings.HasSuffix(entries[i].Path, "middlemarch.epub") {
			mm = &entries[i]
		}
		if strings.HasSuffix(entries[i].Path, "corrupt.epub") && entries[i].Error == "" {
			t.Error("corrupt.epub listed without an error")
		}
	}
	if mm == nil {
		t.Fatal("middlemarch not listed")
	}

	res, err = http.Get(srv.URL + "/pubs/" + mm.ID + "/manifest.json")
	if err != nil {
		t.Fatal(err)
	}
	var man struct {
		Metadata     struct{ Title any } `json:"metadata"`
		ReadingOrder []struct{ Href string }
	}
	if err := json.NewDecoder(res.Body).Decode(&man); err != nil {
		t.Fatal(err)
	}
	res.Body.Close()
	if len(man.ReadingOrder) == 0 {
		t.Fatal("manifest has no reading order")
	}

	// First spine item, resolved relative to the manifest.
	res, err = http.Get(srv.URL + "/pubs/" + mm.ID + "/" + man.ReadingOrder[0].Href)
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(res.Body)
	res.Body.Close()
	if res.StatusCode != 200 || !strings.Contains(string(body), "<html") {
		t.Fatalf("resource: %d %.80q", res.StatusCode, body)
	}

	// Positions service used by the web navigator.
	res, err = http.Get(srv.URL + "/pubs/" + mm.ID + "/~readium/positions.json")
	if err != nil {
		t.Fatal(err)
	}
	var pos struct{ Total int }
	_ = json.NewDecoder(res.Body).Decode(&pos)
	res.Body.Close()
	if pos.Total < 500 {
		t.Fatalf("positions total = %d", pos.Total)
	}

	// Path traversal is refused.
	res, _ = http.Get(srv.URL + "/pubs/Li4vLi4vZXRjL3Bhc3N3ZA/manifest.json") // "../../etc/passwd"
	if res.StatusCode != http.StatusNotFound {
		t.Fatalf("traversal: got %d", res.StatusCode)
	}
}

func TestSearch(t *testing.T) {
	p, err := Open(context.Background(), filepath.Join(sampleDir(t), "Books/george-eliot_middlemarch.epub"))
	if err != nil {
		t.Fatal(err)
	}
	hits, total := Search(context.Background(), p, "LYDGATE", 5)
	if total < 100 || len(hits) != 5 {
		t.Fatalf("total %d, hits %d", total, len(hits))
	}
	h := hits[0]
	if h.Highlight != "Lydgate" || h.Href == "" || h.Progression < 0 || h.Progression > 1 || h.Before == "" || h.After == "" {
		t.Fatalf("hit = %+v", h)
	}
	if strings.Contains(h.Before+h.After, "<") {
		t.Fatalf("markup leaked into context: %+v", h)
	}
	if hits, _ := Search(context.Background(), p, "q", 5); hits != nil {
		t.Fatal("one-character queries should return nothing")
	}
	if hits, total := Search(context.Background(), p, "zzqxv-not-in-the-book", 5); len(hits) != 0 || total != 0 {
		t.Fatal("expected no hits")
	}
}
