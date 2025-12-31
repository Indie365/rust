//! Test for #150464: trying to evaluate const blocks during constant promotion will result in a
//! query cycle, so we shouldn't do it. Evaluation can happen when trying to promote integer
//! division and non-overloaded indexing, where it's necessary for the operation to succeed to be
//! able to use it in a promoted constant.

use std::mem::offset_of;

struct Thing(i32);

fn main() {
    // These used to be promoted, but aren't anymore. As such, they fail to borrow-check.
    let (x, y, z);
    x = &([0][const { 0 }] & 0);
    //~^ ERROR: temporary value dropped while borrowed
    y = &(1 / const { 1 });
    //~^ ERROR: temporary value dropped while borrowed
    z = &(const { 1 } / -1);
    //~^ ERROR: temporary value dropped while borrowed
    (x, y, z);

    // At the time #150464 was reported, the index as evaluated before checking whether the indexed
    // expression and index expression could themselves be promoted. This can't be promoted since
    // it references a local, but it still resulted in a query cycle.
    let temp = [0u8];
    let _ = &(temp[const { 0usize }] & 0u8);
    // #150464 was reported because `offset_of!` started desugaring to a const block in #148151.
    let _ = &(temp[offset_of!(Thing, 0)] & 0u8);

    // Only array indexing can be promoted, but at the time #150464 was reported, the index was
    // evaluated before checking whether the indexed expression is a slice or array. As above,
    // this can't be promoted, but still resulted in a query cycle.
    let temp: &[u8] = &[0u8];
    let _ = &(temp[const { 0usize }] & 0u8);
}
