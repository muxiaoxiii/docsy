//! Keeps only the fonts and XObjects a part's pages actually draw (Split / Extract Pages, #204).
//!
//! In a real book all pages share one `/Resources` dictionary, so every split part carried all
//! ~2,900 image XObjects while its 1,500 pages drew ~300 of them, and the part saved out at the
//! source's size. This pass follows each part's content streams (`Do`, form XObjects included)
//! and drops the `/XObject` entries no page names; the garbage-collecting rewrite on save then
//! drops the objects themselves.

use std::collections::{HashMap, HashSet};

use pdfcraft_cos::{CosError, DecodeBudget, Dict, Document, ObjRef, Object};

use crate::OrganizeError;

/// Bound the traversal while allowing the nesting produced by repeated PDF imports.
pub(super) const MAX_FORM_DEPTH: u8 = 48;
/// Count every resource object and direct child; a graph beyond this is left unpruned.
const MAX_GLYPH_RESOURCE_WORK: usize = 10_000;

/// The dictionary a set of drawn names belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum XKey {
    /// An indirect resource category dictionary.
    Indirect(ObjRef),
    /// An inline category dictionary inside an indirect resources object.
    Resources(ObjRef),
    /// Inline resources on a page or a form stream.
    Page(ObjRef),
}

/// Who owns the resources currently being walked, for the key drawn names are recorded under.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Owner {
    /// An indirect resources object (a page's, or a form XObject's own).
    Resources(ObjRef),
    /// Resources inline on a page or a form stream.
    Page(ObjRef),
}

struct Pruner<'a> {
    doc: &'a Document,
    used: HashMap<XKey, HashSet<Vec<u8>>>,
    fonts: HashMap<XKey, HashSet<Vec<u8>>>,
    trim_fonts: bool,
    /// Dictionaries whose drawn names can't be known for certain (undecodable content, Type 3
    /// glyphs drawing through them). They are left untouched: pruning must never drop an XObject
    /// something still draws.
    unsure: HashSet<XKey>,
    /// An overlarge glyph-resource graph is not safe to prune at all.
    glyph_budget_exhausted: bool,
    /// Nor is a file with forms nested past [`MAX_FORM_DEPTH`]: what the forms there draw isn't
    /// read, and they may draw it through resources shared with content that was.
    too_deep: bool,
    glyph_work_left: usize,
    glyph_seen: HashSet<ObjRef>,
    /// An indirect font's explicit resources have one owner regardless of which page uses it.
    glyph_fonts: HashSet<ObjRef>,
    /// Forms already analysed, with the owner of the resources they drew against: drawing one
    /// again records nothing new, and re-reading it on every `Do` is exponential in the nesting.
    forms_seen: HashSet<(ObjRef, Owner)>,
    /// Owners of resources that content not read whole drew against, whose every form was read
    /// as drawn ([`Pruner::unread`]): once is enough.
    partly_read: HashSet<Owner>,
}

impl Pruner<'_> {
    /// Mark the `/XObject` dictionary of `resources` as one not to prune.
    fn font_key(&self, resources: &Dict, owner: Owner) -> Option<XKey> {
        if !self.trim_fonts { return None; }
        let fonts = resources.get(b"Font")?;
        Some(match fonts.as_ref() {
            Some(r) => XKey::Indirect(r),
            None => match owner {
                Owner::Resources(r) => XKey::Resources(r),
                Owner::Page(r) => XKey::Page(r),
            },
        })
    }

    fn distrust(&mut self, resources: &Dict, owner: Owner) {
        if let Some(key) = self.font_key(resources, owner) {
            self.unsure.insert(key);
        }
        if let Some((_, key)) = self.xobjects(resources, owner) {
            self.unsure.insert(key);
        }
    }

    fn glyph_work(&mut self, count: usize) -> bool {
        if !self.glyph_budget_exhausted
            && let Some(left) = self.glyph_work_left.checked_sub(count)
        {
            self.glyph_work_left = left;
            return true;
        }
        self.glyph_budget_exhausted = true;
        false
    }

    /// Walk one object's direct children without cloning them or recursing. Referenced objects
    /// go on a separate work list, so their borrowed dictionaries stay alive during this pass.
    fn protect_glyph_tree(&mut self, object: &Object, referenced: &mut Vec<ObjRef>) {
        if !self.glyph_work(1) {
            return;
        }
        let mut pending = vec![object];
        while let Some(object) = pending.pop() {
            match object {
                Object::Ref(r) => {
                    // A glyph's forms, patterns and soft masks can share either the XObject
                    // dictionary itself or a resource owner with content we do interpret.
                    self.unsure.insert(XKey::Indirect(*r));
                    self.unsure.insert(XKey::Resources(*r));
                    self.unsure.insert(XKey::Page(*r));
                    if self.glyph_seen.insert(*r) {
                        referenced.push(*r);
                    }
                }
                Object::Array(array) => {
                    if !self.glyph_work(array.len()) {
                        return;
                    }
                    pending.extend(array);
                }
                Object::Dict(_) | Object::Stream(_) => {
                    if let Some(dict) = object.as_dict() {
                        if !self.glyph_work(dict.len()) {
                            return;
                        }
                        pending.extend(dict.iter().map(|(_, value)| value));
                    }
                }
                _ => {}
            }
        }
    }

    /// Glyph programs are not interpreted here. Keep every resource owner reachable from their
    /// resource graph, including nested forms, patterns and soft masks. Data bytes are never
    /// decoded; references are visited once and all direct children count against the budget.
    fn protect_glyph_object(&mut self, object: &Object) {
        let mut referenced = Vec::new();
        self.protect_glyph_tree(object, &mut referenced);
        while !self.glyph_budget_exhausted {
            let Some(r) = referenced.pop() else { break };
            let object = self.doc.get(r);
            self.protect_glyph_tree(&object, &mut referenced);
        }
    }

    fn protect_annotation_appearances(&mut self, annots: &Object, resources: &Dict, owner: Owner) {
        let annots = self.doc.resolve(annots);
        for annot in annots.as_array().into_iter().flatten() {
            let annot = self.doc.resolve(annot);
            if let Some(dict) = annot.as_dict() {
                // Protect widget /MK icon streams (/I, /RI, /IX) from being pruned.
                if let Some(mk) = dict.get(b"MK") {
                    self.protect_glyph_object(mk);
                }
                if let Some(appearance) = dict.get(b"AP") {
                    self.protect_glyph_object(appearance);
                    if let Some(appearances) = self.doc.resolve(appearance).as_dict() {
                        for (_, entry) in appearances.iter() {
                            let entry = self.doc.resolve(entry);
                            match entry.as_ref() {
                                Object::Stream(stream) => self.read_unscoped_appearance(stream, resources, owner),
                                Object::Dict(states) => {
                                    for (_, state) in states.iter() {
                                        if let Object::Stream(stream) = self.doc.resolve(state).as_ref() {
                                            self.read_unscoped_appearance(stream, resources, owner);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    fn read_unscoped_appearance(&mut self, stream: &pdfcraft_cos::Stream, resources: &Dict, owner: Owner) {
        if !stream.dict.contains(b"Resources") {
            match DecodeBudget::page().decode_with_damage(self.doc, stream, pdfcraft_cos::MAX_PAGE_DECODED) {
                Ok((data, false)) => self.content(&data, resources, owner, 0),
                _ => self.unread(resources, owner, 0),
            }
        }
    }

    fn protect_type3_resources(&mut self, resources: &Dict, owner: Owner) {
        if self.glyph_budget_exhausted {
            return;
        }
        let Some(fonts) = resources.get(b"Font").map(|f| self.doc.resolve(f)) else { return };
        let Some(fonts) = fonts.as_dict() else { return };
        // Bound discovery too, but don't spend the glyph-graph budget repeatedly examining an
        // ordinary shared font catalog on every page of a large document.
        if fonts.len() > MAX_GLYPH_RESOURCE_WORK {
            self.glyph_budget_exhausted = true;
            return;
        }
        for (_, font) in fonts.iter() {
            if self.glyph_budget_exhausted {
                return;
            }
            let font_ref = font.as_ref();
            let resolved = self.doc.resolve(font);
            let Some(font) = resolved.as_dict().filter(|f| f.name(b"Subtype") == Some(b"Type3")) else { continue };
            if let Some(glyph_resources) = font.get(b"Resources") {
                if let Some(r) = font_ref
                    && !self.glyph_fonts.insert(r)
                {
                    continue;
                }
                self.protect_glyph_object(glyph_resources);
            } else {
                self.distrust(resources, owner);
                // This root dictionary is already owned by the content caller. Only its
                // referenced descendants can share additional owners elsewhere in the file.
                for (_, value) in resources.iter() {
                    self.protect_glyph_object(value);
                    if self.glyph_budget_exhausted {
                        return;
                    }
                }
            }
        }
    }

    /// The `/XObject` dictionary of `resources`, with the key its drawn names belong to.
    fn xobjects(&self, resources: &Dict, owner: Owner) -> Option<(Dict, XKey)> {
        let x = resources.get(b"XObject")?;
        if let Some(r) = x.as_ref() {
            return Some((self.doc.resolve(x).as_dict()?.clone(), XKey::Indirect(r)));
        }
        let key = match owner {
            Owner::Resources(r) => XKey::Resources(r),
            Owner::Page(p) => XKey::Page(p),
        };
        Some((self.doc.resolve(x).as_dict()?.clone(), key))
    }

    fn protect_indirect_resources(&mut self, resources: &Dict, owner: Owner) {
        // Check for Tiling Patterns or ExtGState /SMask /G forms that omit their own /Resources
        // and therefore inherit the calling page/form's resources.
        if let Some(patterns) = resources.get(b"Pattern").map(|p| self.doc.resolve(p)) {
            if let Some(pat_dict) = patterns.as_dict() {
                for (_, pat) in pat_dict.iter() {
                    if let Object::Stream(s) = self.doc.resolve(pat).as_ref() {
                        if !s.dict.contains(b"Resources") {
                            self.distrust(resources, owner);
                        }
                    }
                }
            }
        }
        if let Some(extgstate) = resources.get(b"ExtGState").map(|g| self.doc.resolve(g)) {
            if let Some(gs_dict) = extgstate.as_dict() {
                for (_, gs) in gs_dict.iter() {
                    if let Some(d) = self.doc.resolve(gs).as_dict() {
                        if let Some(smask) = d.get(b"SMask").map(|m| self.doc.resolve(m)) {
                            if let Some(sm_dict) = smask.as_dict() {
                                if let Some(g_obj) = sm_dict.get(b"G") {
                                    if let Object::Stream(s) = self.doc.resolve(g_obj).as_ref() {
                                        if !s.dict.contains(b"Resources") {
                                            self.distrust(resources, owner);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for subkey in [b"Pattern".as_slice(), b"ExtGState".as_slice(), b"Shading".as_slice()] {
            if let Some(sub) = resources.get(subkey) {
                self.protect_glyph_object(sub);
                if self.glyph_budget_exhausted {
                    return;
                }
            }
        }
    }

    /// Record every XObject name `data` draws with `Do`, descending into form XObjects.
    fn content(&mut self, data: &[u8], resources: &Dict, owner: Owner, depth: u8) {
        self.protect_type3_resources(resources, owner);
        self.protect_indirect_resources(resources, owner);
        let xobjects = self.xobjects(resources, owner);
        let font_key = self.font_key(resources, owner);
        if xobjects.is_none() && font_key.is_none() { return; }
        if depth > MAX_FORM_DEPTH {
            self.too_deep = true;
            return;
        }
        let parsed = pdfcraft_content::parse(data);
        if parsed.skipped != 0 || parsed.ambiguous_images != 0 {
            self.unread(resources, owner, depth);
            return;
        }
        if let Some(key) = font_key {
            self.fonts.entry(key).or_default();
        }
        if let Some((_, key)) = &xobjects {
            self.used.entry(*key).or_default();
        }
        for op in parsed.ops {
            match op.op.as_slice() {
                b"Tf" => {
                    if let Some(key) = font_key {
                        if let Some(name) = op.name(0) {
                            self.fonts.entry(key).or_default().insert(name.to_vec());
                        } else {
                            self.unsure.insert(key);
                        }
                    }
                }
                b"Do" => {
                    let Some((objects, key)) = &xobjects else { continue };
                    let Some(name) = op.name(0) else {
                        self.unread(resources, owner, depth);
                        return;
                    };
                    self.used.entry(*key).or_default().insert(name.to_vec());
                    self.form(objects, name, resources, owner, depth);
                }
                _ => {}
            }
        }
    }

    /// For content that can't be read whole (damaged partway, or not decoding at all): what it
    /// draws is unknown, so its `/XObject` dictionary is kept whole, and every form there is read
    /// as drawn, which also reads every form the part before any damage draws. A form whose
    /// resources are shared keeps what it draws from them too.
    fn unread(&mut self, resources: &Dict, owner: Owner, depth: u8) {
        self.protect_type3_resources(resources, owner);
        self.protect_indirect_resources(resources, owner);
        self.distrust(resources, owner);
        let Some((xobjects, key)) = self.xobjects(resources, owner) else { return };
        self.unsure.insert(key);
        if depth > MAX_FORM_DEPTH {
            self.too_deep = true;
            return;
        }
        if !self.partly_read.insert(owner) {
            return;
        }
        for (name, _) in xobjects.iter() {
            self.form(&xobjects, name, resources, owner, depth);
        }
    }

    /// Record what the XObject `name` of `xobjects` draws when it is a form, drawn from content
    /// with `resources`.
    fn form(&mut self, xobjects: &Dict, name: &[u8], resources: &Dict, owner: Owner, depth: u8) {
        let Some(r) = xobjects.get(name).and_then(Object::as_ref) else { return };
        let Object::Stream(s) = &*self.doc.get(r) else { return };
        let is_form = s
            .dict
            .get(b"Subtype")
            .and_then(|v| self.doc.resolve(v).as_name().map(|n| n == b"Form"))
            .unwrap_or(false);
        if !is_form {
            return;
        }
        let (inner, inner_owner) = match s.dict.get(b"Resources") {
            Some(res) => match res.as_ref() {
                Some(rr) => match self.doc.get(rr).as_dict().cloned() {
                    Some(d) => (d, Owner::Resources(rr)),
                    None => return,
                },
                None => match self.doc.resolve(res).as_dict().cloned() {
                    // The form carries its resources inline: filter them on the form itself.
                    Some(d) => (d, Owner::Page(r)),
                    None => return,
                },
            },
            // A form without its own resources draws against the ones it was invoked with.
            None => (resources.clone(), owner),
        };
        if !self.forms_seen.insert((r, inner_owner)) {
            return;
        }
        #[cfg(test)]
        crate::work(1);
        match DecodeBudget::page().decode_with_damage(self.doc, s, pdfcraft_cos::MAX_PAGE_DECODED) {
            Ok((data, false)) => self.content(&data, &inner, inner_owner, depth + 1),
            Ok((_, true)) | Err(_) => self.unread(&inner, inner_owner, depth + 1),
        }
    }
}

/// The page's content, concatenated (`/Contents` may be one stream or an array) with a newline
/// between pieces (so a trailing `% comment` in one stream never comments out the next stream),
/// decoded against one page's [`DecodeBudget`], and whether a stream is damaged partway (its part
/// is then what decoded before the damage). An error when a stream can't be decoded or the budget
/// runs out: the page may draw names that can't be seen.
pub(crate) fn content_bytes(doc: &Document, contents: &Object) -> Result<(Vec<u8>, bool), CosError> {
    let mut out = Vec::new();
    let mut damaged = false;
    for read in DecodeBudget::page().decode_contents_with_damage(doc, contents) {
        let (data, partial) = read?;
        damaged |= partial;
        out.extend(data);
        out.push(b'\n');
    }
    Ok((out, damaged))
}

/// The resources of a page (as `walk` reports them) with their owner.
fn resolve_resources(doc: &Document, resources: &Object, page: ObjRef) -> Option<(Dict, Owner)> {
    match resources {
        Object::Ref(r) => doc.get(*r).as_dict().cloned().map(|d| (d, Owner::Resources(*r))),
        Object::Dict(d) => Some((d.clone(), Owner::Page(page))),
        _ => None,
    }
}

/// Drop the entries `names` never draws. Returns how many were removed.
fn drop_unused(xobjects: &mut Dict, names: &HashSet<Vec<u8>>) -> usize {
    let unused: Vec<Vec<u8>> = xobjects.iter().map(|(k, _)| k.clone()).filter(|k| !names.contains(k)).collect();
    for k in &unused {
        xobjects.remove(k);
    }
    unused.len()
}

/// Filter the dictionary `key` names to `names`.
fn filter_at(doc: &mut Document, key: XKey, category: &[u8], names: &HashSet<Vec<u8>>) -> Result<usize, OrganizeError> {
    match key {
        XKey::Indirect(r) => {
            let mut removed = 0;
            doc.update_dict(r, |d| removed = drop_unused(d, names))?;
            Ok(removed)
        }
        XKey::Resources(r) => {
            let Some(d) = doc.get(r).as_dict().cloned() else { return Ok(0) };
            let Some(x) = d.get(category) else { return Ok(0) };
            if x.as_ref().is_some() {
                return Ok(0); // recorded as Indirect(r) instead
            }
            let Some(mut xd) = doc.resolve(x).as_dict().cloned() else { return Ok(0) };
            let removed = drop_unused(&mut xd, names);
            if removed > 0 {
                doc.update_dict(r, |d| d.set(category.to_vec(), Object::Dict(xd.clone())))?;
            }
            Ok(removed)
        }
        XKey::Page(p) => {
            let Some(pd) = doc.get(p).as_dict().cloned() else { return Ok(0) };
            let Some(res) = pd.get(b"Resources") else { return Ok(0) };
            if res.as_ref().is_some() {
                return Ok(0); // recorded as Resources(r) instead
            }
            let Some(mut rd) = doc.resolve(res).as_dict().cloned() else { return Ok(0) };
            let Some(x) = rd.get(category) else { return Ok(0) };
            if x.as_ref().is_some() {
                return Ok(0);
            }
            let Some(mut xd) = doc.resolve(x).as_dict().cloned() else { return Ok(0) };
            let removed = drop_unused(&mut xd, names);
            if removed > 0 {
                rd.set(category.to_vec(), Object::Dict(xd));
                doc.update_dict(p, |d| d.set(b"Resources".to_vec(), Object::Dict(rd.clone())))?;
            }
            Ok(removed)
        }
    }
}

/// Drop the page-resource entries the document's pages never draw. Returns how many were removed.
pub fn prune_unused_xobjects(doc: &mut Document) -> Result<usize, OrganizeError> {
    prune_resources(doc, false)
}

/// Form fields can refer to fonts via default appearance strings outside page
/// content. Preserve their font tables, including inherited defaults.
pub fn prune_extracted_resources(doc: &mut Document) -> Result<usize, OrganizeError> {
    let form = doc.root().is_some_and(|r| doc.get(r).as_dict().is_some_and(|d| d.contains(b"AcroForm")));
    prune_resources(doc, !form)
}

fn prune_resources(doc: &mut Document, trim_fonts: bool) -> Result<usize, OrganizeError> {
    let pages = crate::walk(doc)?;
    let mut pruner = Pruner {
        doc,
        used: HashMap::new(),
        fonts: HashMap::new(),
        trim_fonts,
        unsure: HashSet::new(),
        glyph_budget_exhausted: false,
        too_deep: false,
        glyph_work_left: MAX_GLYPH_RESOURCE_WORK,
        glyph_seen: HashSet::new(),
        glyph_fonts: HashSet::new(),
        forms_seen: HashSet::new(),
        partly_read: HashSet::new(),
    };
    // Protect /AcroForm /DR resources so shared XObjects/Fonts referenced by form fields are never pruned.
    if let Some(root) = doc.root() {
        if let Some(acro) = doc
            .get(root)
            .as_dict()
            .and_then(|c| c.get(b"AcroForm"))
            .map(|a| doc.resolve(a))
        {
            if let Some(dr) = acro.as_dict().and_then(|d| d.get(b"DR")) {
                pruner.protect_glyph_object(dr);
            }
        }
    }
    for (page, attrs) in &pages {
        let Some(res) = attrs.get(b"Resources") else { continue };
        let Some((res_dict, owner)) = resolve_resources(pruner.doc, res, *page) else { continue };
        let Some(pd) = pruner.doc.get(*page).as_dict().cloned() else { continue };
        if let Some(annots) = pd.get(b"Annots") {
            // FreeText and widget annotations can have /DA without a usable /AP.
            if let Some(key) = pruner.font_key(&res_dict, owner) {
                if pruner.doc.resolve(annots).as_array().into_iter().flatten().any(|a| {
                    pruner.doc.resolve(a).as_dict().is_some_and(|a| a.contains(b"DA") || a.name(b"Subtype") == Some(b"Widget"))
                }) {
                    pruner.unsure.insert(key);
                }
            }
            pruner.protect_annotation_appearances(annots, &res_dict, owner);
        }
        match pd.get(b"Contents").cloned() {
            None => pruner.content(&[], &res_dict, owner, 0),
            Some(contents) => match content_bytes(pruner.doc, &contents) {
                Ok((data, false)) => pruner.content(&data, &res_dict, owner, 0),
                Ok((_, true)) | Err(_) => pruner.unread(&res_dict, owner, 0),
            },
        }
    }
    let Pruner { used, fonts, unsure, glyph_budget_exhausted, too_deep, .. } = pruner;
    if glyph_budget_exhausted || too_deep {
        return Ok(0);
    }
    let mut removed = 0;
    for (key, names) in used {
        if !unsure.contains(&key) {
            removed += filter_at(doc, key, b"XObject", &names)?;
        }
    }
    for (key, names) in fonts {
        if !unsure.contains(&key) {
            removed += filter_at(doc, key, b"Font", &names)?;
        }
    }
    Ok(removed)
}
