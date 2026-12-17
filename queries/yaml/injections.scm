; The script of a CI step or a task runner's command is shell, as GitHub Actions and GitLab CI run it
; by default.
(block_mapping_pair
  key: (flow_node) @_key
  value: (block_node (block_scalar) @injection.content)
  (#match? @_key "^(run|script|before_script|after_script|command|commands|cmd)$")
  (#set! injection.language "bash")
  (#set! injection.include-children))

(block_mapping_pair
  key: (flow_node) @_key
  value: (flow_node (plain_scalar) @injection.content)
  (#match? @_key "^(run|script|before_script|after_script|command|commands|cmd)$")
  (#set! injection.language "bash")
  (#set! injection.include-children))

(block_mapping_pair
  key: (flow_node) @_key
  value: (block_node
    (block_sequence
      (block_sequence_item
        [(block_node (block_scalar) @injection.content)
         (flow_node (plain_scalar) @injection.content)])))
  (#match? @_key "^(run|script|before_script|after_script|command|commands|cmd)$")
  (#set! injection.language "bash")
  (#set! injection.include-children))
