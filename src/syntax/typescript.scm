[
  (function_declaration
    name: (identifier) @name
    body: (statement_block "{" @header_end) @body)
  (generator_function_declaration
    name: (identifier) @name
    body: (statement_block "{" @header_end) @body)
  (function_signature name: (identifier) @name)
] @definition.function

[
  (class_declaration
    name: (type_identifier) @name
    body: (class_body "{" @header_end) @body)
  (abstract_class_declaration
    name: (type_identifier) @name
    body: (class_body "{" @header_end) @body)
  (variable_declarator
    name: (identifier) @name
    value: (class body: (class_body "{" @header_end) @body))
] @definition.class

[
  (method_definition
    name: [(property_identifier) (private_property_identifier)] @name
    body: (statement_block "{" @header_end) @body)
  (method_signature name: (property_identifier) @name)
  (abstract_method_signature name: (property_identifier) @name)
] @definition.method

(interface_declaration
  name: (type_identifier) @name
  body: (interface_body "{" @header_end) @body) @definition.interface

(type_alias_declaration name: (type_identifier) @name) @definition.type_alias

(enum_declaration
  name: (identifier) @name
  body: (enum_body "{" @header_end) @body) @definition.enum

(internal_module
  name: (identifier) @name
  body: (statement_block "{" @header_end) @body) @definition.namespace

(variable_declarator
  name: (identifier) @name
  value: [
    (arrow_function "=>" @header_end body: (_) @body)
    (function_expression body: (statement_block "{" @header_end) @body)
    (generator_function body: (statement_block "{" @header_end) @body)
  ]) @definition.function

(public_field_definition
  name: [(property_identifier) (private_property_identifier)] @name
  value: [
    (arrow_function "=>" @header_end body: (_) @body)
    (function_expression body: (statement_block "{" @header_end) @body)
    (generator_function body: (statement_block "{" @header_end) @body)
  ]) @definition.method

(import_statement) @import
