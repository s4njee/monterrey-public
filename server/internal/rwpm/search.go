package rwpm

import (
	"context"
	"html"
	"regexp"
	"strings"
	"unicode/utf8"

	"github.com/readium/go-toolkit/pkg/fetcher"
	"github.com/readium/go-toolkit/pkg/pub"
)

// Hit is one search match: the reading-order resource, how far into its text
// the match falls (0–1), and the surrounding text, as for a Readium Locator.
type Hit struct {
	Href        string
	Type        string
	Index       int     // reading-order index
	Progression float64 // within the resource's text
	Before      string
	Highlight   string
	After       string
}

var (
	searchHead   = regexp.MustCompile(`(?is)<(head|script|style)\b.*?</(head|script|style)>`)
	searchTags   = regexp.MustCompile(`(?s)<[^>]*>`)
	searchSpaces = regexp.MustCompile(`\s+`)
)

// resourceText is the visible text of an XHTML resource, whitespace-collapsed.
func resourceText(markup string) string {
	text := searchTags.ReplaceAllString(searchHead.ReplaceAllString(markup, " "), " ")
	return strings.TrimSpace(searchSpaces.ReplaceAllString(html.UnescapeString(text), " "))
}

// contextChars is how much text to keep either side of a match (Readium
// decorations re-anchor on it).
const contextChars = 60

// Search finds query (case-insensitive) in the publication's reading order and
// returns up to limit hits, plus the total number of matches found.
func Search(ctx context.Context, p *pub.Publication, query string, limit int) ([]Hit, int) {
	query = strings.TrimSpace(query)
	if utf8.RuneCountInString(query) < 2 {
		return nil, 0
	}
	re := regexp.MustCompile(`(?i)` + regexp.QuoteMeta(searchSpaces.ReplaceAllString(query, " ")))
	var hits []Hit
	total := 0
	for i, link := range p.Manifest.ReadingOrder {
		if ctx.Err() != nil {
			break
		}
		res := p.Get(ctx, link)
		markup, err := fetcher.ReadResourceAsString(ctx, res)
		res.Close()
		if err != nil {
			continue
		}
		text := resourceText(markup)
		for _, m := range re.FindAllStringIndex(text, -1) {
			total++
			if len(hits) >= limit {
				continue
			}
			mt := ""
			if link.MediaType != nil {
				mt = link.MediaType.String()
			}
			hits = append(hits, Hit{
				Href:        link.Href.String(),
				Type:        mt,
				Index:       i,
				Progression: float64(m[0]) / float64(max(len(text), 1)),
				Before:      tail(text[:m[0]], contextChars),
				Highlight:   text[m[0]:m[1]],
				After:       head(text[m[1]:], contextChars),
			})
		}
	}
	return hits, total
}

// tail returns the last n runes of s; head the first n.
func tail(s string, n int) string {
	runes := []rune(s)
	if len(runes) <= n {
		return s
	}
	return string(runes[len(runes)-n:])
}

func head(s string, n int) string {
	runes := []rune(s)
	if len(runes) <= n {
		return s
	}
	return string(runes[:n])
}
