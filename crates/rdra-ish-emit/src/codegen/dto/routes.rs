//! The routes of the APIs: a type that has a handler for each, so that a service which left one
//! out does not compile, and a function that gives each handler its method and path.

use super::super::api_ir::ApiDecl;
use super::super::rust::fn_ident;
use super::super::Lang;

/// The names the routes take in the file; the function is the last.
pub fn names(lang: Lang) -> [&'static str; 3] {
    match lang {
        Lang::TypeScript => ["ApiHandlers", "ApiRoute", "apiRoutes"],
        Lang::Rust => ["ApiHandlers", "ApiRoute", "api_routes"],
        Lang::Go => ["ApiHandlers", "ApiRoute", "ApiRoutes"],
    }
}

/// `apis` in the order a router takes them in that tries one route after another: `/orders/open`
/// before `/orders/{id}`, which would take its calls.
fn ordered(apis: &[ApiDecl]) -> Vec<&ApiDecl> {
    let mut apis: Vec<&ApiDecl> = apis.iter().collect();
    apis.sort_by_key(|api| {
        let segments = api.path.split('/');
        segments.map(|s| s.contains('{')).collect::<Vec<_>>()
    });
    apis
}

/// The routes of `apis`; empty without one.
pub(super) fn print(lang: Lang, apis: &[ApiDecl]) -> String {
    let apis = ordered(apis);
    if apis.is_empty() {
        return String::new();
    }
    let each = |line: &dyn Fn(&ApiDecl) -> String| -> String {
        apis.iter().map(|api| line(api)).collect()
    };
    match lang {
        Lang::TypeScript => {
            let handlers = each(&|api| {
                format!(
                    "  /** {} {} */\n  {}: H;\n",
                    api.method,
                    comment(&api.path),
                    api.name
                )
            });
            let routes = each(&|api| {
                format!(
                    "    {{ api: {0}Contract, handler: handlers.{0} }},\n",
                    api.name
                )
            });
            format!(
                r#"/** A handler for each API of the model with a method and a path. A service that leaves one out does not compile. */
export type ApiHandlers<H> = Readonly<{{
{handlers}}}>;

/** An API and what serves it. The parameters of `path` are `{{name}}`. */
export type ApiRoute<H> = Readonly<{{ api: Readonly<{{ id: string; method: string; path: string }}>; handler: H }}>;

/**
 * Every API with its handler, for the router. A fixed segment comes before a parameter in its place, so a router
 * that takes the first match finds the right one.
 */
export function apiRoutes<H>(handlers: ApiHandlers<H>): readonly ApiRoute<H>[] {{
  return [
{routes}  ];
}}
"#
            )
        }
        Lang::Rust => {
            let handlers = each(&|api| {
                format!(
                    "    /// `{} {}`\n    pub {}: H,\n",
                    api.method,
                    api.path,
                    fn_ident(&api.id)
                )
            });
            let routes = each(&|api| {
                format!(
                    "        ApiRoute {{ id: {0}::ID, method: {0}::METHOD, path: {0}::PATH, handler: handlers.{0} }},\n",
                    fn_ident(&api.id)
                )
            });
            format!(
                r#"/// A handler for each API of the model with a method and a path. A service that leaves one out
/// does not compile.
#[derive(Debug, Clone)]
pub struct ApiHandlers<H> {{
{handlers}}}

/// An API and what serves it.
#[derive(Debug, Clone)]
pub struct ApiRoute<H> {{
    /// The API's id in the model.
    pub id: &'static str,
    /// The HTTP method.
    pub method: &'static str,
    /// The path, with its parameters as `{{name}}`.
    pub path: &'static str,
    /// What serves it.
    pub handler: H,
}}

/// Every API with its handler, for the router. A fixed segment comes before a parameter in its
/// place, so a router that takes the first match finds the right one.
pub fn api_routes<H>(handlers: ApiHandlers<H>) -> ::std::vec::Vec<ApiRoute<H>> {{
    ::std::vec![
{routes}    ]
}}
"#
            )
        }
        Lang::Go => {
            let handlers = each(&|api| {
                format!(
                    "\t// {0} serves {1} {2}.\n\t{0}(w http.ResponseWriter, r *http.Request)\n",
                    api.name, api.method, api.path
                )
            });
            let routes = each(&|api| format!("\t\t{{{0}Contract, handlers.{0}}},\n", api.name));
            format!(
                r#"// ApiHandlers serves each API of the model with a method and a path. A service that leaves one out
// does not compile.
type ApiHandlers interface {{
{handlers}}}

// ApiRoute is an API and what serves it.
type ApiRoute struct {{
	Api     ApiContract
	Handler http.HandlerFunc
}}

// ApiRoutes returns every API with its handler, for the router: Method and Path of Api make a
// pattern of http.ServeMux. A fixed segment comes before a parameter in its place, so a router
// that takes the first match finds the right one.
func ApiRoutes(handlers ApiHandlers) []ApiRoute {{
	return []ApiRoute{{
{routes}	}}
}}
"#
            )
        }
    }
}

/// Text of the model inside a block comment.
fn comment(text: &str) -> String {
    text.replace("*/", "*\\/")
}
