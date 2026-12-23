//! Server movement parents bound to animated model attachments.
use super::{EntityWorld, Mat4};
use l4d2_formats::anim::{Attachment, Skeleton};
use std::collections::{BTreeMap, HashMap};

struct Binding {
    parent: usize,
    point: Attachment,
    bone: Mat4,
    offset: Mat4,
}

impl Binding {
    fn world(&self, root: Mat4, bone: Mat4) -> Mat4 {
        self.point.world_matrix(root * bone) * self.offset
    }
}

#[derive(Default)]
pub(super) struct Bindings {
    children: BTreeMap<usize, Binding>,
    // Sibling triggers, particles and lights share one pose per parent.
    poses: HashMap<usize, ((usize, f32, f32), Vec<Mat4>)>,
}

impl Bindings {
    pub(super) fn has(&self, id: usize) -> bool {
        self.children.contains_key(&id)
    }

    pub(super) fn remove(&mut self, id: usize) {
        if let Some(b) = self.children.remove(&id) {
            if !self.children.values().any(|other| other.parent == b.parent) {
                self.poses.remove(&b.parent);
            }
        }
    }
}

fn pose(sk: &Skeleton, (seq, local, world): (usize, f32, f32)) -> Vec<Mat4> {
    let Some(sequence) = sk.sequences().get(seq) else { return sk.bind_pose() };
    let values: Vec<_> = sk.pose_params().iter().map(|p| {
        (p.name.as_str(), 0_f32.clamp(p.start.min(p.end), p.start.max(p.end)))
    }).collect();
    sk.pose_scripted(seq, local, sequence.looping(), &values, world)
}

impl EntityWorld {
    fn attachment_clock(&self, parent: usize, sk: &Skeleton, now: f32) -> (usize, f32, f32) {
        self.cine.anims.get(&parent).and_then(|(name, start)| {
            Some((sk.find_sequence(name)?, self.cine.prop_time(parent, *start, now), now))
        }).unwrap_or((0, 0., now))
    }

    fn sample_bone(&mut self, parent: usize, bone: usize) -> Option<Mat4> {
        let model = self.ents[parent].me.mdl.as_ref()?;
        let sk = self.cine.attachment_models.get(model)?;
        let key = self.attachment_clock(parent, sk, self.time);
        let entry = self.cine.attachments.poses.entry(parent)
            .or_insert_with(|| (key, pose(sk, key)));
        if entry.0 != key {
            *entry = (key, pose(sk, key));
        }
        entry.1.get(bone).copied()
    }

    pub(super) fn set_attachment(&mut self, id: usize, name: &str, maintain: bool) {
        let Some(parent) = self.ents[id].parent else { return };
        if !self.ents[id].alive || !self.ents[parent].alive { return; }
        let Some(model) = &self.ents[parent].me.mdl else { return };
        let Some(sk) = self.cine.attachment_models.get(model) else { return };
        let Some(point) = sk.attachments.iter().find(|a| a.name.eq_ignore_ascii_case(name)).cloned()
            else { return };
        let Some(bone) = self.sample_bone(parent, point.bone) else { return };
        let offset = if maintain {
            self.refresh_attachment(id);
            point.world_matrix(self.world_matrix(parent) * bone).inverse() * self.world_matrix(id)
        } else {
            Mat4::IDENTITY
        };
        self.cine.attachments.children.insert(id, Binding { parent, point, bone, offset });
        self.push_moved(id);
    }

    pub(super) fn attachment_transform(&self, id: usize) -> Option<Mat4> {
        let b = self.cine.attachments.children.get(&id)?;
        Some(b.world(self.world_matrix(b.parent), b.bone))
    }

    /// During camera handoff the camera samples the animation at the start
    /// of the blend. All other consumers use the current simulation pose.
    pub fn camera_attachment(&self, id: usize, now: f32) -> Option<Mat4> {
        if now == self.time { return self.attachment_transform(id); }
        let b = self.cine.attachments.children.get(&id)?;
        let sk = self.cine.attachment_models.get(self.ents[b.parent].me.mdl.as_ref()?)?;
        let bones = pose(sk, self.attachment_clock(b.parent, sk, now));
        Some(b.world(self.world_matrix(b.parent), *bones.get(b.point.bone)?))
    }

    // Queued inputs can detach a child before the end-of-tick pose update.
    // Sample the current clock before preserving its absolute transform.
    pub(super) fn refresh_attachment(&mut self, id: usize) -> bool {
        let Some(b) = self.cine.attachments.children.get(&id) else { return false };
        let (parent, index) = (b.parent, b.point.bone);
        if !self.ents[id].alive || !self.ents[parent].alive {
            self.cine.attachments.remove(id);
            return false;
        }
        let Some(bone) = self.sample_bone(parent, index) else { return false };
        let b = self.cine.attachments.children.get_mut(&id).unwrap();
        if b.bone == bone { return false; }
        b.bone = bone;
        true
    }

    pub(super) fn update_attachments(&mut self) {
        let mut changed = Vec::new();
        let mut next = self.cine.attachments.children.keys().next().copied();
        while let Some(id) = next {
            if self.refresh_attachment(id) { changed.push(id); }
            next = self.cine.attachments.children.range(id + 1..).next().map(|(&i, _)| i);
        }
        for id in changed { self.push_moved(id); }
    }
}
