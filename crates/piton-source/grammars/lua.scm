(function_declaration name: [(identifier) (dot_index_expression) (method_index_expression)] @name) @definition.function
(function_call name: (identifier) @name) @reference.call
(function_call name: (dot_index_expression field: (identifier) @name)) @reference.call
(function_call name: (method_index_expression method: (identifier) @name)) @reference.call
