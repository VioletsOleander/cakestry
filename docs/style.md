# Code Style

## Comment

If a comment starts with a capital letter, either a comment is a sentence fragment (a group of words
that is punctuated like a sentence but is grammatically incomplete), this comment should end with a
period (`.`). The period marks the formal end of a write unit.

If a comment starts with a non-capital letter, this comment should not end with a period (`.`),
unless it starts with a code identifier (preferably wrapped in backticks) and forms a complete
sentence.

Example:

```rust
// Comment with capital letter should end with a period.

// comment with non-capital letter should not end with a period

// `function_foo` is an identifier, so this comment should still end with a period.
```

## Order

### Import Order

Write imports from std lib, external lib, parent or sibling modules first, and then declaration for
sub modules, and then imports from sub modules.

This is to make the imports from sub modules looks more reasonable, following a "define firstly and
then use subsequently" pattern.

Example:

```rust
use std::fs;

use clap::Parser;

use super::bar;
use crate::foo;

mod submodule

use submodule::baz;
```

### Group Order

In each file, write code in groups, with the following order:

1. Imports
2. Submodule declarations
3. Imports from submodules
4. Constant definitions.
5. Type aliases
6. Trait definitions.
7. Enumeration declarations
8. Enumeration implementation blocks
9. Struct declarations
10. Struct implementation blocks
11. External type implementation blocks
12. Functions

In each group, put `pub` items first.

Example:

```rust
use std::fs;

mod submodule;

use submodule::foo;

pub const FOO: usize = 0;
const BAR: usize = 0;

pub type PubFooType = foo::PubFooType;
type FooType = foo::FooType;

pub trait PubFooTrait {
    // declarations and/or implementations
}

trait FooTrait {
    // declarations and/or implementations
}

pub enum PubFooEnum {
    // variants
}

enum FooEnum {
    // variants
}

impl PubFooEnum {
    // implementations
}

impl FooEnum {
    // implementation
}

pub struct PubFooStruct {
    // struct fields
}

struct FooStruct {
    // struct fields
}

impl PubFooStruct {
    // implementation
}

impl FooStruct {
    // implementations
}

impl From<PubFooStruct> for ExternalType {
    // implementation
}

pub fn pub_foo_function() {
    // function body
}

fn foo_function() {
    // function body
}
```

### `Impl` Block Order

Write normal `impl` block first, and trait `impl ... for` block after. Normal `impl` block can be
viewed as the type's inherent behaviour, and trait `impl ... for` block can be treated as the type's
extended behaviour to satisfy externally defined protocol/interface.

Example:

```rust
struct Foo;

impl Foo {
    // implementations
}

impl Default for Foo {
    // implementations
}
```

Prefer to use multiple `impl` blocks to contain methods with different focuses. Particularly, prefer
to use different `impl` blocks to contain getters and setters separately. When separate getters and
setters in different `impl` blocks, write getters `impl` block first, because such block is more
concise and shorter, otherwise the usually long getter `impl` block will dominate readers'
attention.

Example:

```rust
struct Foo {
    bar: String,
}

impl Foo {
    // setters here
    pub fn set_bar(&mut self, bar: String) {
        self.bar = bar;
    }
}

impl Foo {
    // getters here
    pub fn bar(&self) -> &str {
        self.bar
    }
}
```

## Statement

### Area Separation

Separate declaration area and operation area, i.e. put a blank line between `let` bindings and
operations (like function calling, arithmetic calculation). Unless there is only one declaration
statement and one operation.

Example:

```rust
fn operation_1(foo: usize, bar: usize) {
    // function body
}

fn operation_2(foo: usize, bar: usize) {
    // function body
}

// Require a blank line between the declaration area and the operation area.

// declaration area
let foo = 1;
let bar = 2;

// operation area
operation_1(foo, bar);
operation_2(foo, bar);
```

```rust
fn operation(foo: usize) {
    // function body
}

// Allow no blank line if only one statement exists in both area, for conciseness.

let foo = 1;
operation(foo);
```

## Method

### `default` and `new`

Implement `default` for constructor without any argument, and implement `new` for constructor with
any argument

It is not necessary to write a `new` without any argument and just simply call `default` inside its
method body.

## Type

### `&str` and `&String`

Prefer `&str` over `&String` in function/method parameter type and return type, as `&str` is more
versatile. Most of the time, we are interested at the sequence of characters instead of the `String`
struct (unless we explicitly wants to know the capacity of the `String` struct).

Example:

```rust
// `&str` as parameter type
fn foo(content: &str) {
    // function body
}

// `&str` as return type
struct Foo {
    content: String
}

impl Foo {
    pub fn content(&self) -> &str {
        self.content
    }
}
```

## Visibility

For passive data structures which does not need to maintain any invariants inside, prefer use `pub` fields
to avoid boilerplate getters and setters.

Example:

```rust
struct Config {
    pub foo: String,
    pub bar: String,
}
```
