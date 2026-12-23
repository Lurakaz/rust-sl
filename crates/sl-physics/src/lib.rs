//! Safe boundary around PhysX 4.1 scene queries and the capsule CCT.
//! A scene is owned by one world. Static actors are populated on demand
//! from the facility broad phase, and evicted when a door or chamber moves.
mod simulation;
pub use simulation::{Impact, Joint, Material, Other, Part, Simulation, State, Surface};
use physx_sys::*;
use rapier3d::prelude::*;
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock},
};

/// Friction and bounce bits with the two combine modes.
type MaterialKey = ([u32; 3], u8, u8);
struct Sdk {
    physics: *mut PxPhysics,
    cooking: *mut PxCooking,
    dispatcher: *mut PxDefaultCpuDispatcher,
    material: *mut PxMaterial,
    materials: HashMap<MaterialKey, *mut PxMaterial>,
}
// SAFETY: process-lifetime SDK handles, accessed only under the mutex.
// PhysX requires a single foundation even across independent test worlds.
unsafe impl Send for Sdk {}
fn sdk() -> std::sync::MutexGuard<'static, Sdk> {
    static SDK: OnceLock<Mutex<Sdk>> = OnceLock::new();
    SDK.get_or_init(|| unsafe {
        let foundation = checked(physx_create_foundation());
        let physics = checked(physx_create_physics(foundation));
        let params = PxCookingParams_new(PxPhysics_getTolerancesScale(physics));
        Mutex::new(Sdk {
            physics,
            cooking: checked(phys_PxCreateCooking(0x04010100, foundation, &params)),
            dispatcher: checked(phys_PxDefaultCpuDispatcherCreate(0, null_mut())),
            material: checked(PxPhysics_createMaterial_mut(physics, 0.6, 0.6, 0.)),
            materials: HashMap::new(),
        })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

fn checked<T>(p: *mut T) -> *mut T {
    assert!(
        !p.is_null(),
        "PhysX could not create {}",
        std::any::type_name::<T>()
    );
    p
}
fn vec3(v: Vector<f32>) -> PxVec3 {
    PxVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}
fn pose(at: Isometry<f32>) -> PxTransform {
    let q = at.rotation.quaternion();
    PxTransform {
        p: vec3(at.translation.vector),
        q: PxQuat {
            x: q.i,
            y: q.j,
            z: q.k,
            w: q.w,
        },
    }
}
fn filter(mask: u32) -> PxFilterData {
    PxFilterData {
        word0: mask,
        word1: 0,
        word2: 0,
        word3: 0,
    }
}

pub struct Scene {
    scene: *mut PxScene,
    manager: *mut PxControllerManager,
    actors: HashMap<ColliderHandle, (*mut PxActor, Isometry<f32>)>,
    ray: *mut PxRaycastCallback,
    sweep: *mut PxSweepCallback,
    overlap: *mut PxOverlapCallback,
}
// SAFETY: ownership transfers all actors, buffers and manager together.
// No native pointers escape. Each query requires exclusive access.
unsafe impl Send for Scene {}
impl Drop for Scene {
    fn drop(&mut self) {
        unsafe {
            PxControllerManager_release_mut(self.manager);
            for a in self.actors.values() {
                PxActor_release_mut(a.0);
            }
            PxScene_release_mut(self.scene);
            delete_raycast_callback(self.ray);
            delete_sweep_callback(self.sweep);
            delete_overlap_callback(self.overlap);
        }
    }
}
impl Default for Scene {
    fn default() -> Self {
        let sdk = sdk();
        unsafe {
            let mut desc = PxSceneDesc_new(PxPhysics_getTolerancesScale(sdk.physics));
            desc.cpuDispatcher = sdk.dispatcher.cast();
            desc.filterShader = get_default_simulation_filter_shader();
            let scene = checked(PxPhysics_createScene_mut(sdk.physics, &desc));
            let manager = checked(phys_PxCreateControllerManager(scene, false));
            PxControllerManager_setOverlapRecoveryModule_mut(manager, true);
            PxControllerManager_setPreciseSweeps_mut(manager, true);
            Self {
                scene,
                manager,
                actors: HashMap::new(),
                ray: checked(create_raycast_buffer()),
                sweep: checked(create_sweep_buffer()),
                overlap: checked(create_overlap_buffer()),
            }
        }
    }
}

pub struct CapsuleMove {
    pub center: Vector<f32>,
    pub motion: Vector<f32>,
    pub height: f32,
    pub radius: f32,
    pub slope: f32,
    pub step: f32,
    pub skin: f32,
    pub min_move: f32,
    pub dt: f32,
}
pub struct Contact {
    pub distance: f32,
    pub normal: Vector<f32>,
}
/// One collider touched by `Scene::sphere_cast_all`.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub collider: ColliderHandle,
    /// Zero when the cast starts inside the collider, with `point` unset.
    pub distance: f32,
    pub point: Vector<f32>,
}
unsafe extern "C" fn more_touches(_: *const PxSweepHit, _: u32, _: *mut std::ffi::c_void) -> bool {
    false
}
unsafe extern "C" fn query_done(_: *mut std::ffi::c_void) {}

fn set_data<T>(dst: &mut PxBoundedData, src: &[T]) {
    dst.count = src.len().try_into().unwrap();
    dst.data = src.as_ptr().cast();
    dst.stride = std::mem::size_of::<T>() as u32;
}

impl Sdk {
    // The geometry structs all have a PxGeometry base at offset zero.
    // createShape copies it and retains a reference to any cooked mesh.
    unsafe fn shape(&self, g: *const PxGeometry) -> *mut PxShape {
        PxPhysics_createShape_mut(
            self.physics,
            g,
            self.material,
            true,
            PxShapeFlags {
                mBits: PxShapeFlag::eSCENE_QUERY_SHAPE as u8,
            },
        )
    }
    unsafe fn triangles(&self, vertices: &[Point<f32>], faces: &[[u32; 3]]) -> *mut PxShape {
        let mut desc = PxTriangleMeshDesc_new();
        set_data(&mut desc.points, vertices);
        set_data(&mut desc.triangles, faces);
        let mesh = PxCooking_createTriangleMesh(
            self.cooking,
            &desc,
            PxPhysics_getPhysicsInsertionCallback_mut(self.physics),
            null_mut(),
        );
        if mesh.is_null() {
            return null_mut();
        }
        let g = PxTriangleMeshGeometry_new_1(
            mesh,
            &PxMeshScale_new(),
            PxMeshGeometryFlags { mBits: 0 },
        );
        let shape = self.shape((&raw const g).cast());
        PxTriangleMesh_release_mut(mesh);
        shape
    }
    unsafe fn convert(&self, shape: &dyn Shape, at: &mut Isometry<f32>) -> *mut PxShape {
        if let Some(b) = shape.as_cuboid() {
            // PhysX requires positive extents even for zero-thickness panels.
            let g = PxBoxGeometry_new_2(vec3(b.half_extents.map(|v| v.max(0.00001))));
            self.shape((&raw const g).cast())
        } else if let Some(b) = shape.as_ball() {
            let g = PxSphereGeometry_new_1(b.radius);
            self.shape((&raw const g).cast())
        } else if let Some(b) = shape.as_capsule() {
            let axis = b.segment.b - b.segment.a;
            if axis.norm_squared() < 1e-12 {
                let g = PxSphereGeometry_new_1(b.radius);
                return self.shape((&raw const g).cast());
            }
            if let Some(rot) = Rotation::rotation_between(&Vector::x(), &axis) {
                at.rotation *= rot;
            }
            let g = PxCapsuleGeometry_new_1(b.radius, axis.norm() * 0.5);
            self.shape((&raw const g).cast())
        } else if let Some(mesh) = shape.as_trimesh() {
            self.triangles(mesh.vertices(), mesh.indices())
        } else if let Some(field) = shape.as_heightfield() {
            let (v, i) = field.to_trimesh();
            self.triangles(&v, &i)
        } else if let Some(hull) = shape.as_convex_polyhedron() {
            let mut desc = PxConvexMeshDesc_new();
            set_data(&mut desc.points, hull.points());
            desc.flags.mBits = PxConvexFlag::eCOMPUTE_CONVEX as u16;
            let mesh = PxCooking_createConvexMesh(
                self.cooking,
                &desc,
                PxPhysics_getPhysicsInsertionCallback_mut(self.physics),
                null_mut(),
            );
            if mesh.is_null() {
                return null_mut();
            }
            let g = PxConvexMeshGeometry_new_1(
                mesh,
                &PxMeshScale_new(),
                PxConvexMeshGeometryFlags { mBits: 0 },
            );
            let shape = self.shape((&raw const g).cast());
            PxConvexMesh_release_mut(mesh);
            shape
        } else {
            null_mut()
        }
    }
}

impl Scene {
    pub fn evict(&mut self, h: ColliderHandle) {
        if let Some((actor, _)) = self.actors.remove(&h) {
            unsafe { PxActor_release_mut(actor) }
        }
    }
    /// Follows a moved collider without recreating its actor.
    pub fn relocate(&mut self, h: ColliderHandle, c: &Collider) {
        if let Some(&(actor, axis)) = self.actors.get(&h) {
            unsafe { PxRigidActor_setGlobalPose_mut(actor.cast(), &pose(c.position() * axis), false) }
        }
    }
    pub fn insert(&mut self, h: ColliderHandle, c: &Collider, mask: u32) -> bool {
        if self.actors.contains_key(&h) {
            return true;
        }
        let sdk = sdk();
        let mut at = *c.position();
        unsafe {
            let shape = sdk.convert(c.shape(), &mut at);
            if shape.is_null() {
                return false;
            }
            PxShape_setQueryFilterData_mut(shape, &filter(mask));
            if c.contact_skin() > 0. {
                PxShape_setContactOffset_mut(shape, c.contact_skin());
            }
            let actor = checked(PxPhysics_createRigidStatic_mut(sdk.physics, &pose(at)));
            let attached = PxRigidActor_attachShape_mut(actor.cast(), shape);
            PxShape_release_mut(shape);
            if !attached {
                PxActor_release_mut(actor.cast());
                return false;
            }
            PxScene_addActor_mut(self.scene, actor.cast(), null_mut());
            self.actors.insert(h, (actor.cast(), c.position().inverse() * at));
        }
        true
    }
    pub fn move_capsule(&mut self, m: &CapsuleMove, mask: u32) -> Option<(Vector<f32>, u8)> {
        if !m
            .center
            .iter()
            .chain(m.motion.iter())
            .all(|v| v.is_finite())
            || m.dt <= 0.
            || m.radius <= 0.
            || m.skin <= 0.
        {
            return None;
        }
        // The transient CCT prevents previous riders' cached contacts from
        // affecting another player, and excludes all dynamic controller actors.
        // A freshly assigned transform can already be within the contact
        // offset without penetrating the core capsule. PhysX MTD only resolves
        // the latter. Restore the support margin before a downward move.
        let mut center = m.center;
        let support = m.height * 0.5 - m.radius + m.skin;
        if m.motion.y < 0. && support > 0. {
            if let Some(hit) = self.sphere_cast(center, m.radius, -Vector::y() * support, mask) {
                let lift = support - hit.distance;
                if hit.normal.y > 0.9999 && lift > 0.00001 && lift <= m.skin + 0.0001 {
                    center.y += lift;
                }
            }
        }
        let material = sdk().material;
        unsafe {
            let d = checked(PxCapsuleControllerDesc_new_alloc());
            (*d).material = material;
            (*d).position = PxExtendedVec3 {
                x: m.center.x.into(),
                y: center.y.into(),
                z: m.center.z.into(),
            };
            (*d).radius = m.radius;
            (*d).height = (m.height - 2. * m.radius).max(0.0001);
            (*d).slopeLimit = m.slope.to_radians().cos().max(0.);
            (*d).stepOffset = m.step.min(m.height);
            (*d).contactOffset = m.skin;
            let controller = PxControllerManager_createController_mut(self.manager, d.cast());
            PxCapsuleControllerDesc_delete(d);
            if controller.is_null() {
                return None;
            }
            let data = filter(mask);
            let mut filters = PxControllerFilters_new(&data, null_mut(), null_mut());
            filters.mFilterFlags.mBits = PxQueryFlag::eSTATIC as u16;
            let flags = PxController_move_mut(
                controller,
                &vec3(m.motion),
                m.min_move,
                m.dt,
                &filters,
                null(),
            );
            let p = *PxController_getPosition(controller);
            PxController_release_mut(controller);
            Some((vector![p.x as f32, p.y as f32, p.z as f32], flags.mBits))
        }
    }
    pub fn raycast(&mut self, origin: Vector<f32>, motion: Vector<f32>, mask: u32) -> bool {
        let Some(dir) = motion.try_normalize(1e-6) else {
            return false;
        };
        unsafe {
            let f = PxQueryFilterData_new_1(
                &filter(mask),
                PxQueryFlags {
                    mBits: PxQueryFlag::eSTATIC as u16,
                },
            );
            PxScene_raycast(
                self.scene,
                &vec3(origin),
                &vec3(dir),
                motion.norm(),
                self.ray,
                PxHitFlags {
                    mBits: PxHitFlag::eDEFAULT as u16,
                },
                &f,
                null_mut(),
                null(),
            ) && (*self.ray).hasBlock
                && (*self.ray).block.distance > 0.
        }
    }
    /// Physics.Raycast: the nearest collider, ignoring those around the origin.
    pub fn raycast_hit(&mut self, origin: Vector<f32>, motion: Vector<f32>, mask: u32) -> Option<Touch> {
        if !self.raycast(origin, motion, mask) {
            return None;
        }
        let hit = unsafe { (*self.ray).block };
        let actor = hit.actor.cast::<PxActor>();
        let (&collider, _) = self.actors.iter().find(|(_, a)| a.0 == actor)?;
        let point = vector![hit.position.x, hit.position.y, hit.position.z];
        Some(Touch { collider, distance: hit.distance, point })
    }
    pub fn overlap(&mut self, center: Vector<f32>, radius: f32, mask: u32) -> bool {
        unsafe {
            let f = PxQueryFilterData_new_1(
                &filter(mask),
                PxQueryFlags {
                    mBits: (PxQueryFlag::eSTATIC | PxQueryFlag::eANY_HIT) as u16,
                },
            );
            let g = PxSphereGeometry_new_1(radius);
            PxScene_overlap(
                self.scene,
                (&raw const g).cast(),
                &PxTransform_new_1(&vec3(center)),
                self.overlap,
                &f,
                null_mut(),
            )
        }
    }
    /// Physics.SphereCastNonAlloc with a 32 hit buffer, in no defined order.
    pub fn sphere_cast_all(
        &mut self,
        start: Vector<f32>,
        radius: f32,
        motion: Vector<f32>,
        mask: u32,
    ) -> Vec<Touch> {
        let Some(dir) = motion.try_normalize(1e-6) else {
            return Vec::new();
        };
        unsafe {
            let f = PxQueryFilterData_new_1(
                &filter(mask),
                PxQueryFlags {
                    mBits: (PxQueryFlag::eSTATIC | PxQueryFlag::eNO_BLOCK) as u16,
                },
            );
            let g = PxSphereGeometry_new_1(radius);
            let mut buffer = [std::mem::zeroed::<PxSweepHit>(); 32];
            let callback = checked(create_sweep_callback(
                more_touches,
                query_done,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                null_mut(),
            ));
            PxScene_sweep(
                self.scene,
                (&raw const g).cast(),
                &PxTransform_new_1(&vec3(start)),
                &vec3(dir),
                motion.norm(),
                callback,
                PxHitFlags {
                    mBits: PxHitFlag::eDEFAULT as u16,
                },
                &f,
                null_mut(),
                null(),
                0.,
            );
            let count = ((*callback).nbTouches as usize).min(buffer.len());
            delete_sweep_callback(callback);
            buffer[..count]
                .iter()
                .filter_map(|h| {
                    let actor = h.actor.cast::<PxActor>();
                    let (&collider, _) = self.actors.iter().find(|(_, a)| a.0 == actor)?;
                    let point = vector![h.position.x, h.position.y, h.position.z];
                    Some(Touch {
                        collider,
                        distance: h.distance.max(0.),
                        point: if h.distance > 0. { point } else { Vector::zeros() },
                    })
                })
                .collect()
        }
    }
    pub fn sphere_cast(
        &mut self,
        start: Vector<f32>,
        radius: f32,
        motion: Vector<f32>,
        mask: u32,
    ) -> Option<Contact> {
        let dir = motion.try_normalize(1e-6)?;
        unsafe {
            let f = PxQueryFilterData_new_1(
                &filter(mask),
                PxQueryFlags {
                    mBits: PxQueryFlag::eSTATIC as u16,
                },
            );
            let g = PxSphereGeometry_new_1(radius);
            if !PxScene_sweep(
                self.scene,
                (&raw const g).cast(),
                &PxTransform_new_1(&vec3(start)),
                &vec3(dir),
                motion.norm(),
                self.sweep,
                PxHitFlags {
                    mBits: (PxHitFlag::eDEFAULT | PxHitFlag::eMTD) as u16,
                },
                &f,
                null_mut(),
                null(),
                0.,
            ) || !(*self.sweep).hasBlock
            {
                return None;
            }
            let h = (*self.sweep).block;
            Some(Contact {
                distance: h.distance,
                normal: vector![h.normal.x, h.normal.y, h.normal.z],
            })
        }
    }
}
