#include <string.h>
#include <tree_sitter/api.h>
const TSLanguage *tree_sitter_rust(void);
/* Writes (start, end, colour class) triples; returns how many, or UINT32_MAX when the query is bad. */
uint32_t gr_spike_spans(const uint8_t *src, size_t len, const uint8_t *q, size_t qlen, uint32_t *out, size_t cap) {
  TSParser *p = ts_parser_new();
  if (!ts_parser_set_language(p, tree_sitter_rust())) return UINT32_MAX;
  TSTree *t = ts_parser_parse_string(p, NULL, (const char *)src, (uint32_t)len);
  uint32_t eo; TSQueryError et;
  TSQuery *query = ts_query_new(tree_sitter_rust(), (const char *)q, (uint32_t)qlen, &eo, &et);
  if (!query) return UINT32_MAX;
  TSQueryCursor *c = ts_query_cursor_new();
  ts_query_cursor_exec(c, query, ts_tree_root_node(t));
  TSQueryMatch m; uint32_t ix, n = 0;
  while (ts_query_cursor_next_capture(c, &m, &ix) && (size_t)(n + 1) * 3 <= cap) {
    TSNode node = m.captures[ix].node; uint32_t nl;
    const char *name = ts_query_capture_name_for_id(query, m.captures[ix].index, &nl);
    uint32_t k = !strncmp(name, "keyword", 7) ? 1 : !strncmp(name, "string", 6) ? 2 : !strncmp(name, "comment", 7) ? 3
               : !strncmp(name, "function", 8) ? 4 : !strncmp(name, "type", 4) ? 5 : 0;
    out[n*3] = ts_node_start_byte(node); out[n*3+1] = ts_node_end_byte(node); out[n*3+2] = k; n++;
  }
  ts_query_cursor_delete(c); ts_query_delete(query); ts_tree_delete(t); ts_parser_delete(p);
  return n;
}
