[
  (function_declaration
    name: (identifier) @name
    body: (statement_block "{" @header_end) @body)
  (generator_function_declaration
    name: (identifier) @name
    body: (statement_block "{" @header_end) @body)
] @definition.function

[
  (class_declaration
    name: (identifier) @name
    body: (class_body "{" @header_end) @body)
  (variable_declarator
    name: (identifier) @name
    value: (class body: (class_body "{" @header_end) @body))
] @definition.class

(method_definition
  name: [(property_identifier) (private_property_identifier)] @name
  body: (statement_block "{" @header_end) @body) @definition.method

(variable_declarator
  name: (identifier) @name
  value: [
    (arrow_function "=>" @header_end body: (_) @body)
    (function_expression body: (statement_block "{" @header_end) @body)
    (generator_function body: (statement_block "{" @header_end) @body)
  ]) @definition.function

(field_definition
  property: [(property_identifier) (private_property_identifier)] @name
  value: [
    (arrow_function "=>" @header_end body: (_) @body)
    (function_expression body: (statement_block "{" @header_end) @body)
    (generator_function body: (statement_block "{" @header_end) @body)
  ]) @definition.method

(import_statement) @import

; A static require is useful as an import when it occupies the whole statement.
((program
  [
    (expression_statement
      (call_expression
        !optional_chain
        function: (identifier) @_require
        arguments: (arguments . (string) .)))
    (lexical_declaration
      . (variable_declarator
        value: (call_expression
          !optional_chain
          function: (identifier) @_require
          arguments: (arguments . (string) .))) .)
    (variable_declaration
      . (variable_declarator
        value: (call_expression
          !optional_chain
          function: (identifier) @_require
          arguments: (arguments . (string) .))) .)
  ] @import)
  (#eq? @_require "require"))

; Recognize named properties of CommonJS exports only at module scope.
((program
  (expression_statement
    (assignment_expression
      left: (member_expression
        !optional_chain
        object: [(identifier) (member_expression)] @_exports
        property: (property_identifier) @name)
      right: [
        (arrow_function "=>" @header_end body: (_) @body)
        (function_expression body: (statement_block "{" @header_end) @body)
        (generator_function body: (statement_block "{" @header_end) @body)
      ]) @definition.function))
  (#match? @_exports "^(module\\s*\\.\\s*)?exports$"))
