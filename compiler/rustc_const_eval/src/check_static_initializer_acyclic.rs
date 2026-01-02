use rustc_data_structures::fx::{FxHashMap, FxHashSet};
use rustc_data_structures::graph::scc::Sccs;
use rustc_data_structures::graph::{DirectedGraph, Successors};
use rustc_hir as hir;
use rustc_index::{IndexVec, newtype_index};
use rustc_middle::mir::interpret::{AllocId, GlobalAlloc};
use rustc_middle::ty::TyCtxt;
use rustc_span::ErrorGuaranteed;
use rustc_span::def_id::LocalDefId;

// --- graph indices
newtype_index! {
    struct StaticNodeIdx {}
}
newtype_index! {
    #[derive(Ord, PartialOrd)]
    struct StaticSccIdx {}
}

// --- adjacency-list graph for rustc_data_structures::graph::scc
struct StaticRefGraph {
    succ: IndexVec<StaticNodeIdx, Vec<StaticNodeIdx>>,
}

impl DirectedGraph for StaticRefGraph {
    type Node = StaticNodeIdx;

    fn num_nodes(&self) -> usize {
        self.succ.len()
    }
}

impl Successors for StaticRefGraph {
    fn successors(&self, n: StaticNodeIdx) -> impl Iterator<Item = StaticNodeIdx> {
        self.succ[n].iter().copied()
    }
}

pub(crate) fn check_static_initializer_acyclic(
    tcx: TyCtxt<'_>,
    _: (),
) -> Result<(), ErrorGuaranteed> {
    // Collect local statics
    let mut statics: Vec<LocalDefId> = Vec::new();
    for item_id in tcx.hir_free_items() {
        let item = tcx.hir_item(item_id);
        if matches!(item.kind, hir::ItemKind::Static(..)) {
            statics.push(item.owner_id.def_id);
        }
    }

    // Fast path
    if statics.is_empty() {
        return Ok(());
    }

    // Map statics to dense node indices
    let mut node_of: FxHashMap<LocalDefId, StaticNodeIdx> = FxHashMap::default();
    let mut def_of: IndexVec<StaticNodeIdx, LocalDefId> = IndexVec::new();
    for &def_id in statics.iter() {
        let idx = def_of.push(def_id);
        node_of.insert(def_id, idx);
    }

    let mut graph = StaticRefGraph { succ: IndexVec::from_elem_n(Vec::new(), def_of.len()) };

    // Build edges by evaluating each static initializer and scanning provenance
    for &from_def in &statics {
        let from_node = node_of[&from_def];

        // If const-eval already errored for this static, skip (we don't want noisy follow-ups).
        let Ok(root_alloc) = tcx.eval_static_initializer(from_def) else {
            continue;
        };

        let mut out_edges: FxHashSet<StaticNodeIdx> = FxHashSet::default();
        collect_referenced_local_statics(tcx, root_alloc, &node_of, &mut out_edges);
        #[allow(rustc::potential_query_instability)]
        graph.succ[from_node].extend(out_edges);
    }

    // 4) SCCs
    let sccs: Sccs<StaticNodeIdx, StaticSccIdx> = Sccs::new(&graph); // :contentReference[oaicite:4]{index=4}

    // Group members by SCC
    let mut members: IndexVec<StaticSccIdx, Vec<StaticNodeIdx>> =
        IndexVec::from_elem_n(Vec::new(), sccs.num_sccs());

    for i in 0..def_of.len() {
        let n = StaticNodeIdx::from_usize(i);
        members[sccs.scc(n)].push(n);
    }

    // 5) Emit errors for cyclic SCCs
    let mut first_guar: Option<ErrorGuaranteed> = None;

    for scc in sccs.all_sccs() {
        let nodes = &members[scc];
        if nodes.is_empty() {
            continue;
        }

        let is_cycle = nodes.len() > 1
            || (nodes.len() == 1 && graph.successors(nodes[0]).any(|x| x == nodes[0]));
        if !is_cycle {
            continue;
        }

        let head_def = def_of[nodes[0]];
        let head_span = tcx.def_span(head_def);

        let mut diag = tcx.dcx().struct_span_err(
            head_span,
            format!(
                "static initializer forms a cycle involving `{}`",
                tcx.def_path_str(head_def.to_def_id()),
            ),
        );

        for &n in nodes {
            let d = def_of[n];
            diag.span_label(tcx.def_span(d), "part of this cycle");
        }

        diag.note(format!(
            "cyclic static initializer references are not supported for target `{}`",
            tcx.sess.target.llvm_target
        ));

        let guar = diag.emit();
        first_guar.get_or_insert(guar);
    }

    match first_guar {
        Some(g) => Err(g),
        None => Ok(()),
    }
}

// Traverse allocations reachable from the static initializer allocation and collect local-static targets.
fn collect_referenced_local_statics<'tcx>(
    tcx: TyCtxt<'tcx>,
    root_alloc: rustc_middle::mir::interpret::ConstAllocation<'tcx>,
    node_of: &FxHashMap<LocalDefId, StaticNodeIdx>,
    out: &mut FxHashSet<StaticNodeIdx>,
) {
    let mut stack: Vec<AllocId> = Vec::new();
    let mut seen: FxHashSet<AllocId> = FxHashSet::default();

    // Scan the root allocation for pointers first.
    push_ptr_alloc_ids(root_alloc.inner(), &mut stack);

    while let Some(alloc_id) = stack.pop() {
        if !seen.insert(alloc_id) {
            continue;
        }

        match tcx.global_alloc(alloc_id) {
            GlobalAlloc::Static(def_id) => {
                if let Some(local_def) = def_id.as_local()
                    && let Some(&node) = node_of.get(&local_def)
                {
                    out.insert(node);
                }
            }

            GlobalAlloc::Memory(const_alloc) => {
                push_ptr_alloc_ids(const_alloc.inner(), &mut stack);
            }

            _ => {
                // Functions, vtables, etc: ignore
            }
        }
    }
}

// Extract all AllocIds referenced by pointers in this allocation via provenance.
fn push_ptr_alloc_ids(alloc: &rustc_middle::mir::interpret::Allocation, stack: &mut Vec<AllocId>) {
    for (_, prov) in alloc.provenance().ptrs().iter() {
        stack.push(prov.alloc_id());
    }
}
