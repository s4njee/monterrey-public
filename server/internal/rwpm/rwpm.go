// Package rwpm opens EPUB files with the Readium go-toolkit and serves them as
// Readium Web Publications: a JSON manifest plus the resources it links to.
// The web reader (Readium ts-toolkit) consumes this; see plan S1.4.4.
//
// CBZ is deliberately not handled here: go-toolkit v0.16.2's image parser panics
// on archives containing unrecognised entries (e.g. Thumbs.db), sorts pages
// lexically (10 before 2) and ignores ComicInfo.xml. See docs/adr/0002.
package rwpm

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"net/http"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/readium/go-toolkit/pkg/asset"
	"github.com/readium/go-toolkit/pkg/manifest"
	"github.com/readium/go-toolkit/pkg/mediatype"
	"github.com/readium/go-toolkit/pkg/parser"
	"github.com/readium/go-toolkit/pkg/parser/epub"
	"github.com/readium/go-toolkit/pkg/pub"
	"github.com/readium/go-toolkit/pkg/streamer"
	"github.com/readium/go-toolkit/pkg/util/url"
)

// Open parses a local EPUB. Panics inside the toolkit are turned into errors so
// one malformed book can't take the server down.
func Open(ctx context.Context, file string) (p *pub.Publication, err error) {
	defer func() {
		if r := recover(); r != nil {
			p, err = nil, fmt.Errorf("readium parser panic: %v", r)
		}
	}()
	abs, err := filepath.Abs(file)
	if err != nil {
		return nil, err
	}
	u, err := url.FromFilepath(abs)
	if err != nil {
		return nil, err
	}
	s := streamer.New(streamer.Config{
		IgnoreDefaultParsers: true,
		Parsers:              []parser.PublicationParser{epub.NewParser(nil)},
		AddServiceLinks:      true, // exposes /~readium/positions for the web navigator
		InferPageCount:       true,
	})
	return s.Open(ctx, asset.File(u), "")
}

// Library serves every EPUB under a root folder. Publications are opened
// lazily and kept open. This is a development harness (spike S0.3.2) until the
// real library index lands in M1; IDs are base64url-encoded relative paths.
type Library struct {
	root *os.Root
	dir  string

	mu   sync.Mutex
	pubs map[string]*pub.Publication
}

func NewLibrary(dir string) (*Library, error) {
	root, err := os.OpenRoot(dir)
	if err != nil {
		return nil, err
	}
	return &Library{root: root, dir: dir, pubs: map[string]*pub.Publication{}}, nil
}

type Entry struct {
	ID    string `json:"id"`
	Path  string `json:"path"`
	Title string `json:"title,omitempty"`
	Error string `json:"error,omitempty"`
}

// List walks the library and opens each file to read its title.
func (l *Library) List(ctx context.Context) ([]Entry, error) {
	var out []Entry
	err := fs.WalkDir(l.root.FS(), ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() && strings.HasPrefix(d.Name(), ".") && p != "." {
			return fs.SkipDir
		}
		ext := strings.ToLower(path.Ext(p))
		if d.IsDir() || ext != ".epub" {
			return nil
		}
		e := Entry{ID: base64.RawURLEncoding.EncodeToString([]byte(p)), Path: p}
		if pb, err := l.get(ctx, e.ID); err != nil {
			e.Error = err.Error()
		} else {
			e.Title = pb.Manifest.Metadata.Title()
		}
		out = append(out, e)
		return nil
	})
	slices.SortFunc(out, func(a, b Entry) int { return strings.Compare(a.Path, b.Path) })
	return out, err
}

var errNotFound = errors.New("publication not found")

func (l *Library) get(ctx context.Context, id string) (*pub.Publication, error) {
	l.mu.Lock()
	defer l.mu.Unlock()
	if p, ok := l.pubs[id]; ok {
		return p, nil
	}
	rel, err := base64.RawURLEncoding.DecodeString(id)
	if err != nil {
		return nil, errNotFound
	}
	// os.Root refuses paths escaping the library (.., absolute, symlinks).
	if _, err := l.root.Stat(string(rel)); err != nil {
		return nil, errNotFound
	}
	p, err := Open(ctx, filepath.Join(l.dir, string(rel)))
	if err != nil {
		return nil, fmt.Errorf("open %s: %w", rel, err)
	}
	l.pubs[id] = p
	return p, nil
}

// Handler mounts:
//
//	GET {prefix}/                       list of publications
//	GET {prefix}/{id}/manifest.json     Readium Web Publication Manifest
//	GET {prefix}/{id}/{resource...}     a resource linked from the manifest
func (l *Library) Handler(prefix string) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET "+prefix+"/{$}", func(w http.ResponseWriter, r *http.Request) {
		entries, err := l.List(r.Context())
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(entries)
	})
	mux.HandleFunc("GET "+prefix+"/{id}/manifest.json", func(w http.ResponseWriter, r *http.Request) {
		p, err := l.get(r.Context(), r.PathValue("id"))
		if err != nil {
			writeOpenError(w, err)
			return
		}
		ServeManifest(w, r, p, RequestBase(r)+r.URL.Path)
	})
	mux.HandleFunc("GET "+prefix+"/{id}/{resource...}", func(w http.ResponseWriter, r *http.Request) {
		p, err := l.get(r.Context(), r.PathValue("id"))
		if err != nil {
			writeOpenError(w, err)
			return
		}
		ServeResource(w, r, p, r.PathValue("resource"))
	})
	return mux
}

// ServeManifest writes the publication's RWPM with a self link of selfURL
// (absolute). Resource hrefs in the manifest are relative to it.
func ServeManifest(w http.ResponseWriter, r *http.Request, p *pub.Publication, selfURL string) {
	self, err := url.URLFromString(selfURL)
	if err != nil {
		http.Error(w, "bad self url", http.StatusInternalServerError)
		return
	}
	mt := mediatype.ReadiumWebpubManifest
	if slices.Contains(p.Manifest.Metadata.ConformsTo, manifest.ProfileDivina) {
		mt = mediatype.ReadiumDivinaManifest
	}
	data, err := json.Marshal(p.Manifest.ToMap(&manifest.Link{
		Rels:      manifest.Strings{"self"},
		MediaType: &mt,
		Href:      manifest.NewHREF(self),
	}))
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", mt.String())
	w.Header().Set("Cache-Control", "private, no-cache")
	_, _ = w.Write(data)
}

// ServeResource writes one resource (or service document such as
// ~readium/positions.json) of the publication, with Range support.
func ServeResource(w http.ResponseWriter, r *http.Request, p *pub.Publication, resource string) {
	href, err := url.URLFromDecodedPath(path.Clean(resource))
	if err != nil {
		http.Error(w, "bad resource path", http.StatusBadRequest)
		return
	}
	link := p.LinkWithHref(href)
	if link == nil {
		// Services (e.g. ~readium/positions) aren't in the reading order or
		// resources, but Publication.Get still resolves them.
		link = &manifest.Link{Href: manifest.NewHREF(href)}
	}
	res := p.Get(r.Context(), *link)
	defer res.Close()
	// Whole-resource read is fine for EPUB parts and comic pages; ServeContent
	// then handles Range and conditional requests.
	data, rerr := res.Read(r.Context(), 0, 0)
	if rerr != nil {
		http.Error(w, rerr.Error(), http.StatusNotFound)
		return
	}
	ct := ""
	if l := res.Link(); l.MediaType != nil {
		ct = l.MediaType.String()
	} else if link.MediaType != nil {
		ct = link.MediaType.String()
	}
	if ct != "" {
		w.Header().Set("Content-Type", ct)
	}
	w.Header().Set("Cache-Control", "private, max-age=3600")
	http.ServeContent(w, r, path.Base(resource), time.Time{}, bytes.NewReader(data))
}

func writeOpenError(w http.ResponseWriter, err error) {
	if errors.Is(err, errNotFound) {
		http.Error(w, "publication not found", http.StatusNotFound)
		return
	}
	http.Error(w, err.Error(), http.StatusUnprocessableEntity)
}

// RequestBase is scheme://host of the request (honouring X-Forwarded-Proto).
func RequestBase(r *http.Request) string {
	scheme := "http"
	if r.TLS != nil || r.Header.Get("X-Forwarded-Proto") == "https" {
		scheme = "https"
	}
	return scheme + "://" + r.Host
}

// Cache keeps recently used publications open, keyed by an opaque key (e.g.
// book id + fingerprint, so a changed file is reopened).
type Cache struct {
	mu    sync.Mutex
	max   int
	items map[string]*pub.Publication
	order []string // least recently used first
}

func NewCache(max int) *Cache { return &Cache{max: max, items: map[string]*pub.Publication{}} }

// Get returns the cached publication for key or opens file.
func (c *Cache) Get(ctx context.Context, key, file string) (*pub.Publication, error) {
	c.mu.Lock()
	if p, ok := c.items[key]; ok {
		c.touch(key)
		c.mu.Unlock()
		return p, nil
	}
	c.mu.Unlock()

	p, err := Open(ctx, file)
	if err != nil {
		return nil, err
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	if existing, ok := c.items[key]; ok { // opened concurrently
		p.Close()
		c.touch(key)
		return existing, nil
	}
	c.items[key] = p
	c.order = append(c.order, key)
	for len(c.order) > c.max {
		old := c.order[0]
		c.order = c.order[1:]
		// Not closed here: a request may still be serving from it. The fetcher
		// holds a zip reader; it is released when garbage collected.
		delete(c.items, old)
	}
	return p, nil
}

func (c *Cache) touch(key string) {
	for i, k := range c.order {
		if k == key {
			c.order = append(append(c.order[:i:i], c.order[i+1:]...), key)
			return
		}
	}
}
