; A fence is coloured in the language its info string names; the text of a paragraph, heading or
; list item by Markdown's inline grammar.
(fenced_code_block
  (info_string (language) @injection.language)
  (code_fence_content) @injection.content
  (#set! injection.include-children))

((inline) @injection.content
  (#set! injection.language "markdown_inline")
  (#set! injection.include-children))
