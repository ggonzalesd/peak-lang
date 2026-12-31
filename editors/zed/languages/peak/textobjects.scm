(function body: (block "{" (_)* @function.inside "}")) @function.around
(lambda body: (block "{" (_)* @function.inside "}")) @function.around
(test body: (block "{" (_)* @function.inside "}")) @function.around
(struct body: (field_list "{" (_)* @class.inside "}")) @class.around
(enum body: (variant_list "{" (_)* @class.inside "}")) @class.around
(interface body: (method_list "{" (_)* @class.inside "}")) @class.around
(impl body: (method_list "{" (_)* @class.inside "}")) @class.around
(comment)+ @comment.around
