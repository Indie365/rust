//@ only-nvptx64
//@ ignore-backends: gcc
#![crate_type = "rlib"]
#![no_std]
struct Bar(&'static Bar);
static FOO: Bar = Bar(&FOO); //~ ERROR static initializer forms a cycle involving `FOO`
