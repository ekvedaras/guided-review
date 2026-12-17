; Markdown's block structure in the highlighter's own capture names.
(atx_heading (inline) @keyword)
(setext_heading (paragraph) @keyword)

[
  (atx_h1_marker)
  (atx_h2_marker)
  (atx_h3_marker)
  (atx_h4_marker)
  (atx_h5_marker)
  (atx_h6_marker)
  (setext_h1_underline)
  (setext_h2_underline)
  (list_marker_plus)
  (list_marker_minus)
  (list_marker_star)
  (list_marker_dot)
  (list_marker_parenthesis)
  (task_list_marker_checked)
  (task_list_marker_unchecked)
  (thematic_break)
  (block_quote_marker)
] @punctuation.special

[
  (indented_code_block)
  (code_fence_content)
] @string

(fenced_code_block_delimiter) @punctuation.delimiter
(info_string) @attribute

(link_label) @tag
(link_destination) @string.special
(link_title) @string

[
  (minus_metadata)
  (plus_metadata)
] @comment

(backslash_escape) @string.special
