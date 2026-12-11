(function_declaration
  name: (identifier) @name
  body: (block "{" @header_end) @body) @definition.function

(function_declaration
  name: (identifier) @name
  !body) @definition.function

(method_declaration
  name: (field_identifier) @name
  body: (block "{" @header_end) @body) @definition.method

(method_declaration
  name: (field_identifier) @name
  !body) @definition.method

(method_elem name: (field_identifier) @name) @definition.method

(type_spec name: (type_identifier) @name) @definition.type

(type_alias name: (type_identifier) @name) @definition.type_alias

(import_declaration) @import
