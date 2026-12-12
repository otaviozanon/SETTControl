//! AMD fan control through ADLX, as in FanControl's ADLX plugin (Rem0o/FanControl.ADLX): every
//! point of the manual fan curve gets the same speed, zero RPM is on only at 0 %, and the
//! original curve and zero RPM state are written back on restore. Needs an RDNA card.
//!
//! Vtable slots come from the C vtables in the ADLX SDK headers (`ISystem.h`, `IGPUTuning.h`,
//! `IGPUManualFanTuning.h`).

use std::{
    ffi::{CStr, c_char, c_void},
    ptr::null_mut,
    rc::Rc,
};

use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::{GetProcAddress, LoadLibraryW},
};

use super::GpuFan;

type Obj = *mut c_void;

/// `ADLX_MAKE_FULL_VER(1, 4, 0, 110)`, the SDK version these slots were taken from.
const FULL_VERSION: u64 = (1 << 48) | (4 << 32) | 110;

// IADLXInterface: Acquire, Release, QueryInterface.
const RELEASE: usize = 1;
const QUERY_INTERFACE: usize = 2;
// IADLXSystem has no IADLXInterface base.
const SYSTEM_GET_GPUS: usize = 1;
const SYSTEM_GET_GPU_TUNING: usize = 8;
// IADLXList: Size, Empty, Begin, End, At, Clear, Remove_Back, Add_Back; then the typed At.
const LIST_BEGIN: usize = 5;
const LIST_END: usize = 6;
const LIST_AT_TYPED: usize = 11;
const GPU_NAME: usize = 7;
const TUNING_IS_SUPPORTED_FAN: usize = 10;
const TUNING_GET_FAN: usize = 16;
const FAN_GET_RANGES: usize = 3;
const FAN_GET_STATES: usize = 4;
const FAN_SET_STATES: usize = 7;
const FAN_IS_SUPPORTED_ZERO_RPM: usize = 8;
const FAN_GET_ZERO_RPM: usize = 9;
const FAN_SET_ZERO_RPM: usize = 10;
const STATE_GET_SPEED: usize = 3;
const STATE_SET_SPEED: usize = 4;
const STATE_GET_TEMP: usize = 5;
const STATE_SET_TEMP: usize = 6;

/// `ADLX_OK`, `ADLX_ALREADY_ENABLED`, `ADLX_ALREADY_INITIALIZED` (`ADLX_SUCCEEDED`).
fn succeeded(r: i32) -> bool {
    (0..=2).contains(&r)
}

fn check(r: i32, what: &str) -> Result<(), String> {
    if succeeded(r) {
        Ok(())
    } else {
        Err(format!("{what}: ADLX error {r}"))
    }
}

/// Function pointer at `slot` of `obj`'s vtable.
unsafe fn method<F: Copy>(obj: Obj, slot: usize) -> F {
    unsafe {
        let vtable = *(obj as *const *const *const c_void);
        std::mem::transmute_copy(&*vtable.add(slot))
    }
}

unsafe fn release(obj: Obj) {
    if !obj.is_null() {
        let f: unsafe extern "system" fn(Obj) -> i32 = unsafe { method(obj, RELEASE) };
        unsafe { f(obj) };
    }
}

unsafe fn get_obj(obj: Obj, slot: usize) -> Result<Obj, i32> {
    let f: unsafe extern "system" fn(Obj, *mut Obj) -> i32 = unsafe { method(obj, slot) };
    let mut out = null_mut();
    let r = unsafe { f(obj, &mut out) };
    if succeeded(r) && !out.is_null() {
        Ok(out)
    } else {
        Err(r)
    }
}

unsafe fn get_int(obj: Obj, slot: usize) -> Result<i32, i32> {
    let f: unsafe extern "system" fn(Obj, *mut i32) -> i32 = unsafe { method(obj, slot) };
    let mut v = 0;
    let r = unsafe { f(obj, &mut v) };
    if succeeded(r) { Ok(v) } else { Err(r) }
}

unsafe fn set_int(obj: Obj, slot: usize, v: i32) -> i32 {
    let f: unsafe extern "system" fn(Obj, i32) -> i32 = unsafe { method(obj, slot) };
    unsafe { f(obj, v) }
}

unsafe fn get_bool(obj: Obj, slot: usize) -> Option<bool> {
    let f: unsafe extern "system" fn(Obj, *mut u8) -> i32 = unsafe { method(obj, slot) };
    let mut v = 0u8;
    succeeded(unsafe { f(obj, &mut v) }).then_some(v != 0)
}

/// Items of an ADLX list through its typed `At`; each must be released.
unsafe fn list_items(list: Obj) -> Vec<Obj> {
    let begin: unsafe extern "system" fn(Obj) -> u32 = unsafe { method(list, LIST_BEGIN) };
    let end: unsafe extern "system" fn(Obj) -> u32 = unsafe { method(list, LIST_END) };
    let at: unsafe extern "system" fn(Obj, u32, *mut Obj) -> i32 =
        unsafe { method(list, LIST_AT_TYPED) };
    let (b, e) = unsafe { (begin(list), end(list)) };
    (b..e)
        .filter_map(|i| {
            let mut item = null_mut();
            (succeeded(unsafe { at(list, i, &mut item) }) && !item.is_null()).then_some(item)
        })
        .collect()
}

/// The loaded library and the system services; terminated when the last fan is dropped.
struct Adlx {
    lib: HMODULE,
    tuning: Obj,
    terminate: unsafe extern "C" fn() -> i32,
}

impl Drop for Adlx {
    fn drop(&mut self) {
        unsafe {
            release(self.tuning);
            (self.terminate)();
            FreeLibrary(self.lib);
        }
    }
}

unsafe fn gpu_name(gpu: Obj) -> String {
    let f: unsafe extern "system" fn(Obj, *mut *const c_char) -> i32 =
        unsafe { method(gpu, GPU_NAME) };
    let mut p = std::ptr::null();
    if succeeded(unsafe { f(gpu, &mut p) }) && !p.is_null() {
        unsafe { CStr::from_ptr(p) }
            .to_string_lossy()
            .trim()
            .to_owned()
    } else {
        String::new()
    }
}

/// One entry per name in `names` (the AMD cards in DXGI order): the ADLX GPU with that name,
/// else the next unused one; `None` when the card has no manual fan tuning.
pub fn open(names: &[&str]) -> Result<Vec<Option<AdlxFan>>, String> {
    let dll = crate::wide("amdadlx64.dll");
    let lib = unsafe { LoadLibraryW(dll.as_ptr()) };
    if lib.is_null() {
        return Err("amdadlx64.dll not found".into());
    }
    let init = unsafe { GetProcAddress(lib, c"ADLXInitialize".as_ptr().cast()) };
    let terminate = unsafe { GetProcAddress(lib, c"ADLXTerminate".as_ptr().cast()) };
    let (Some(init), Some(terminate)) = (init, terminate) else {
        unsafe { FreeLibrary(lib) };
        return Err("ADLXInitialize not found".into());
    };
    let init: unsafe extern "C" fn(u64, *mut Obj) -> i32 = unsafe { std::mem::transmute(init) };
    let terminate: unsafe extern "C" fn() -> i32 = unsafe { std::mem::transmute(terminate) };
    let mut system = null_mut();
    let r = unsafe { init(FULL_VERSION, &mut system) };
    if !succeeded(r) || system.is_null() {
        unsafe { FreeLibrary(lib) };
        return Err(format!("ADLXInitialize: ADLX error {r}"));
    }
    let tuning = unsafe { get_obj(system, SYSTEM_GET_GPU_TUNING) }.unwrap_or(null_mut());
    let adlx = Rc::new(Adlx {
        lib,
        tuning,
        terminate,
    });
    if tuning.is_null() {
        return Err("GetGPUTuningServices failed".into());
    }
    let list = unsafe { get_obj(system, SYSTEM_GET_GPUS) }
        .map_err(|r| format!("GetGPUs: ADLX error {r}"))?;
    let mut gpus: Vec<Option<(Obj, String)>> = unsafe { list_items(list) }
        .into_iter()
        .map(|g| Some((g, unsafe { gpu_name(g) })))
        .collect();
    unsafe { release(list) };
    let mut out = Vec::new();
    for name in names {
        let fan = pick(&gpus, name)
            .and_then(|i| gpus[i].take())
            .and_then(|(gpu, _)| AdlxFan::open(gpu, &adlx));
        out.push(fan);
    }
    for (gpu, _) in gpus.into_iter().flatten() {
        unsafe { release(gpu) };
    }
    Ok(out)
}

/// The unused ADLX GPU named `name`, else the first unused one.
fn pick<T>(gpus: &[Option<(T, String)>], name: &str) -> Option<usize> {
    gpus.iter()
        .position(|g| g.as_ref().is_some_and(|(_, n)| n == name.trim()))
        .or_else(|| gpus.iter().position(Option::is_some))
}

#[repr(C)]
#[derive(Default)]
struct IntRange {
    min: i32,
    max: i32,
    step: i32,
}

/// `IADLXManualFanTuning` of one card.
pub struct AdlxFan {
    fan: Obj,
    gpu: Obj,
    list: Obj,
    /// Speed range of the curve points, in percent.
    range: (i32, i32),
    /// Original zero RPM state; `None` when the card has no zero RPM.
    zero_rpm: Option<bool>,
    zero_now: bool,
    /// Original `(temperature, speed)` of every curve point.
    original: Vec<(i32, i32)>,
    last: Option<i32>,
    touched: bool,
    _adlx: Rc<Adlx>,
}

impl AdlxFan {
    /// Takes ownership of `gpu`.
    fn open(gpu: Obj, adlx: &Rc<Adlx>) -> Option<Self> {
        let t = adlx.tuning;
        let mut iface = null_mut();
        unsafe {
            let supported: unsafe extern "system" fn(Obj, Obj, *mut u8) -> i32 =
                method(t, TUNING_IS_SUPPORTED_FAN);
            let get: unsafe extern "system" fn(Obj, Obj, *mut Obj) -> i32 =
                method(t, TUNING_GET_FAN);
            let mut s = 0u8;
            if !succeeded(supported(t, gpu, &mut s))
                || s == 0
                || !succeeded(get(t, gpu, &mut iface))
                || iface.is_null()
            {
                release(gpu);
                return None;
            }
        }
        let iid = crate::wide("IADLXManualFanTuning");
        let mut fan = null_mut();
        let r = unsafe {
            let qi: unsafe extern "system" fn(Obj, *const u16, *mut Obj) -> i32 =
                method(iface, QUERY_INTERFACE);
            let r = qi(iface, iid.as_ptr(), &mut fan);
            release(iface);
            r
        };
        if !succeeded(r) || fan.is_null() {
            unsafe { release(gpu) };
            return None;
        }
        let mut me = Self {
            fan,
            gpu,
            list: null_mut(),
            range: (0, 100),
            zero_rpm: None,
            zero_now: false,
            original: Vec::new(),
            last: None,
            touched: false,
            _adlx: adlx.clone(),
        };
        me.list = unsafe { get_obj(fan, FAN_GET_STATES) }.ok()?;
        me.original = me
            .states(|_, s| unsafe {
                Ok((get_int(s, STATE_GET_TEMP)?, get_int(s, STATE_GET_SPEED)?))
            })
            .ok()
            .filter(|o| !o.is_empty())?;
        if unsafe { get_bool(fan, FAN_IS_SUPPORTED_ZERO_RPM) } == Some(true) {
            me.zero_rpm = unsafe { get_bool(fan, FAN_GET_ZERO_RPM) };
            me.zero_now = me.zero_rpm.unwrap_or(false);
        }
        let (mut speed, mut temp) = (IntRange::default(), IntRange::default());
        let ranges: unsafe extern "system" fn(Obj, *mut IntRange, *mut IntRange) -> i32 =
            unsafe { method(fan, FAN_GET_RANGES) };
        if succeeded(unsafe { ranges(fan, &mut speed, &mut temp) }) && speed.max > speed.min {
            me.range = (speed.min, speed.max);
        }
        Some(me)
    }

    /// Runs `f` on every curve point, in order.
    fn states<T>(&self, mut f: impl FnMut(usize, Obj) -> Result<T, i32>) -> Result<Vec<T>, i32> {
        let items = unsafe { list_items(self.list) };
        let out = items.iter().enumerate().map(|(i, &s)| f(i, s)).collect();
        for s in items {
            unsafe { release(s) };
        }
        out
    }

    /// Changes every curve point with `set`, then hands the curve to the driver.
    fn write_curve(&self, mut set: impl FnMut(usize, Obj) -> i32) -> Result<(), String> {
        self.states(|i, s| {
            let r = set(i, s);
            if succeeded(r) { Ok(()) } else { Err(r) }
        })
        .map_err(|r| format!("fan curve: ADLX error {r}"))?;
        let apply: unsafe extern "system" fn(Obj, Obj) -> i32 =
            unsafe { method(self.fan, FAN_SET_STATES) };
        check(unsafe { apply(self.fan, self.list) }, "SetFanTuningStates")
    }

    fn set_zero_rpm(&mut self, on: bool) -> Result<(), String> {
        if self.zero_rpm.is_none() || self.zero_now == on {
            return Ok(());
        }
        let f: unsafe extern "system" fn(Obj, u8) -> i32 =
            unsafe { method(self.fan, FAN_SET_ZERO_RPM) };
        check(unsafe { f(self.fan, on as u8) }, "SetZeroRPMState")?;
        self.zero_now = on;
        Ok(())
    }
}

impl GpuFan for AdlxFan {
    fn backend(&self) -> &'static str {
        "ADLX"
    }

    fn set_percent(&mut self, percent: f32) -> Result<(), String> {
        let value = percent.round() as i32;
        self.touched = true;
        if self.set_zero_rpm(value == 0).is_err() && self.zero_rpm == Some(self.zero_now) {
            self.zero_rpm = None;
        }
        if self.last == Some(value) {
            return Ok(());
        }
        let speed = value.clamp(self.range.0, self.range.1);
        self.write_curve(|_, s| unsafe { set_int(s, STATE_SET_SPEED, speed) })?;
        self.last = Some(value);
        Ok(())
    }

    fn restore(&mut self) {
        if !self.touched {
            return;
        }
        if let Some(z) = self.zero_rpm {
            let _ = self.set_zero_rpm(z);
        }
        let original = &self.original;
        let _ = self.write_curve(|i, s| match original.get(i) {
            Some(&(temp, speed)) => unsafe {
                let r = set_int(s, STATE_SET_TEMP, temp);
                if succeeded(r) {
                    set_int(s, STATE_SET_SPEED, speed)
                } else {
                    r
                }
            },
            None => 0,
        });
        self.last = None;
        self.touched = false;
    }
}

impl Drop for AdlxFan {
    fn drop(&mut self) {
        self.restore();
        unsafe {
            release(self.list);
            release(self.fan);
            release(self.gpu);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Fake ADLX objects with C vtables laid out as in the SDK headers (slots written out by
    //! hand, independent of the constants above), counting references.

    use super::*;
    use std::cell::{Cell, RefCell};

    #[repr(C)]
    struct Fake<T> {
        vt: *const usize,
        refs: Cell<i32>,
        data: T,
    }

    unsafe fn me<'a, T>(o: Obj) -> &'a Fake<T> {
        unsafe { &*(o as *const Fake<T>) }
    }

    extern "system" fn acquire<T>(o: Obj) -> i32 {
        let f = unsafe { me::<T>(o) };
        f.refs.set(f.refs.get() + 1);
        f.refs.get()
    }

    extern "system" fn unref<T>(o: Obj) -> i32 {
        let f = unsafe { me::<T>(o) };
        f.refs.set(f.refs.get() - 1);
        assert!(f.refs.get() >= 0, "released too often");
        f.refs.get()
    }

    extern "system" fn unused() {
        panic!("unexpected vtable slot");
    }

    fn obj<T>(len: usize, slots: &[(usize, *const ())], data: T) -> Obj {
        let mut vt = vec![unused as *const () as usize; len];
        vt[0] = acquire::<T> as *const () as usize;
        vt[1] = unref::<T> as *const () as usize;
        for &(i, f) in slots {
            vt[i] = f as usize;
        }
        let vt = Box::leak(vt.into_boxed_slice()).as_ptr();
        Box::into_raw(Box::new(Fake {
            vt,
            refs: Cell::new(1),
            data,
        }))
        .cast()
    }

    fn refs<T>(o: Obj) -> i32 {
        unsafe { me::<T>(o) }.refs.get()
    }

    struct St {
        temp: Cell<i32>,
        speed: Cell<i32>,
    }
    extern "system" fn st_get_speed(o: Obj, v: *mut i32) -> i32 {
        unsafe { *v = me::<St>(o).data.speed.get() };
        0
    }
    extern "system" fn st_set_speed(o: Obj, v: i32) -> i32 {
        unsafe { me::<St>(o) }.data.speed.set(v);
        0
    }
    extern "system" fn st_get_temp(o: Obj, v: *mut i32) -> i32 {
        unsafe { *v = me::<St>(o).data.temp.get() };
        0
    }
    extern "system" fn st_set_temp(o: Obj, v: i32) -> i32 {
        unsafe { me::<St>(o) }.data.temp.set(v);
        0
    }

    struct List(Vec<Obj>);
    extern "system" fn list_begin(_: Obj) -> u32 {
        0
    }
    extern "system" fn list_end(o: Obj) -> u32 {
        unsafe { me::<List>(o) }.data.0.len() as u32
    }
    extern "system" fn list_at(o: Obj, i: u32, out: *mut Obj) -> i32 {
        let item = unsafe { me::<List>(o) }.data.0[i as usize];
        acquire::<St>(item);
        unsafe { *out = item };
        0
    }

    fn curve(list: Obj) -> Vec<(i32, i32)> {
        unsafe { me::<List>(list) }
            .data
            .0
            .iter()
            .map(|&s| {
                let d = &unsafe { me::<St>(s) }.data;
                (d.temp.get(), d.speed.get())
            })
            .collect()
    }

    struct Fan {
        list: Obj,
        zero_supported: u8,
        zero: Cell<u8>,
        zero_calls: Cell<u32>,
        zero_result: Cell<i32>,
        range: (i32, i32),
        applied: RefCell<Vec<Vec<(i32, i32)>>>,
        apply_result: Cell<i32>,
    }
    extern "system" fn fan_qi(o: Obj, iid: *const u16, out: *mut Obj) -> i32 {
        let len = (0..).take_while(|&i| unsafe { *iid.add(i) } != 0).count();
        let iid = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(iid, len) });
        if iid != "IADLXManualFanTuning" {
            return 9;
        }
        acquire::<Fan>(o);
        unsafe { *out = o };
        0
    }
    extern "system" fn fan_ranges(o: Obj, speed: *mut IntRange, temp: *mut IntRange) -> i32 {
        let (min, max) = unsafe { me::<Fan>(o) }.data.range;
        unsafe {
            *speed = IntRange { min, max, step: 1 };
            *temp = IntRange {
                min: 25,
                max: 100,
                step: 1,
            };
        }
        0
    }
    extern "system" fn fan_states(o: Obj, out: *mut Obj) -> i32 {
        let list = unsafe { me::<Fan>(o) }.data.list;
        acquire::<List>(list);
        unsafe { *out = list };
        0
    }
    extern "system" fn fan_apply(o: Obj, list: Obj) -> i32 {
        let d = &unsafe { me::<Fan>(o) }.data;
        assert_eq!(list, d.list);
        d.applied.borrow_mut().push(curve(list));
        d.apply_result.get()
    }
    extern "system" fn fan_zero_supported(o: Obj, v: *mut u8) -> i32 {
        unsafe { *v = me::<Fan>(o).data.zero_supported };
        0
    }
    extern "system" fn fan_get_zero(o: Obj, v: *mut u8) -> i32 {
        unsafe { *v = me::<Fan>(o).data.zero.get() };
        0
    }
    extern "system" fn fan_set_zero(o: Obj, v: u8) -> i32 {
        let d = &unsafe { me::<Fan>(o) }.data;
        d.zero_calls.set(d.zero_calls.get() + 1);
        if d.zero_result.get() == 0 {
            d.zero.set(v);
        }
        d.zero_result.get()
    }

    struct Tuning {
        supported: u8,
        fan: Obj,
    }
    extern "system" fn tuning_supported(o: Obj, _gpu: Obj, v: *mut u8) -> i32 {
        unsafe { *v = me::<Tuning>(o).data.supported };
        0
    }
    extern "system" fn tuning_get_fan(o: Obj, _gpu: Obj, out: *mut Obj) -> i32 {
        let fan = unsafe { me::<Tuning>(o) }.data.fan;
        acquire::<Fan>(fan);
        unsafe { *out = fan };
        0
    }

    thread_local! {
        static TERMINATED: Cell<u32> = const { Cell::new(0) };
    }
    extern "C" fn terminate() -> i32 {
        TERMINATED.with(|t| t.set(t.get() + 1));
        0
    }

    struct Rig {
        states: Vec<Obj>,
        list: Obj,
        fan: Obj,
        tuning: Obj,
        gpu: Obj,
    }

    const ORIGINAL: [(i32, i32); 5] = [(40, 20), (50, 30), (60, 50), (70, 70), (80, 100)];

    fn rig(supported: u8, zero_supported: u8) -> Rig {
        let states: Vec<Obj> = ORIGINAL
            .iter()
            .map(|&(t, s)| {
                obj(
                    7,
                    &[
                        (3, st_get_speed as *const ()),
                        (4, st_set_speed as *const ()),
                        (5, st_get_temp as *const ()),
                        (6, st_set_temp as *const ()),
                    ],
                    St {
                        temp: Cell::new(t),
                        speed: Cell::new(s),
                    },
                )
            })
            .collect();
        let list = obj(
            13,
            &[
                (5, list_begin as *const ()),
                (6, list_end as *const ()),
                (11, list_at as *const ()),
            ],
            List(states.clone()),
        );
        let fan = obj(
            23,
            &[
                (2, fan_qi as *const ()),
                (3, fan_ranges as *const ()),
                (4, fan_states as *const ()),
                (7, fan_apply as *const ()),
                (8, fan_zero_supported as *const ()),
                (9, fan_get_zero as *const ()),
                (10, fan_set_zero as *const ()),
            ],
            Fan {
                list,
                zero_supported,
                zero: Cell::new(1),
                zero_calls: Cell::new(0),
                zero_result: Cell::new(0),
                range: (20, 100),
                applied: RefCell::new(Vec::new()),
                apply_result: Cell::new(0),
            },
        );
        let tuning = obj(
            18,
            &[
                (10, tuning_supported as *const ()),
                (16, tuning_get_fan as *const ()),
            ],
            Tuning { supported, fan },
        );
        let gpu = obj(19, &[], ());
        Rig {
            states,
            list,
            fan,
            tuning,
            gpu,
        }
    }

    impl Rig {
        fn adlx(&self) -> Rc<Adlx> {
            Rc::new(Adlx {
                lib: null_mut(),
                tuning: self.tuning,
                terminate,
            })
        }
        fn fan(&self) -> &Fan {
            &unsafe { me::<Fan>(self.fan) }.data
        }
        fn applied(&self) -> Vec<Vec<(i32, i32)>> {
            self.fan().applied.borrow().clone()
        }
        fn flat(speed: i32) -> Vec<(i32, i32)> {
            ORIGINAL.iter().map(|&(t, _)| (t, speed)).collect()
        }
        /// Everything ADLX handed out was released; the GPU and tuning services, owned by
        /// the code under test, are gone.
        fn assert_released(&self) {
            assert_eq!(refs::<Fan>(self.fan), 1);
            assert_eq!(refs::<List>(self.list), 1);
            for &s in &self.states {
                assert_eq!(refs::<St>(s), 1);
            }
            assert_eq!(refs::<()>(self.gpu), 0);
            assert_eq!(refs::<Tuning>(self.tuning), 0);
        }
    }

    #[test]
    fn flat_curve_zero_rpm_and_restore_like_fancontrol() {
        let r = rig(1, 1);
        TERMINATED.with(|t| t.set(0));
        let adlx = r.adlx();
        let mut fan = AdlxFan::open(r.gpu, &adlx).expect("supported card");
        drop(adlx);
        assert_eq!(fan.original, ORIGINAL);
        assert_eq!(fan.range, (20, 100));

        fan.set_percent(55.4).unwrap();
        assert_eq!(r.fan().zero.get(), 0, "zero RPM goes off above 0 %");
        assert_eq!(r.applied(), [Rig::flat(55)]);

        fan.set_percent(55.2).unwrap();
        assert_eq!(
            r.applied().len(),
            1,
            "same rounded value is not written again"
        );

        fan.set_percent(5.0).unwrap();
        assert_eq!(
            r.applied().last().unwrap(),
            &Rig::flat(20),
            "clamped to the range"
        );

        fan.set_percent(0.0).unwrap();
        assert_eq!(r.fan().zero.get(), 1, "zero RPM on at 0 %");
        assert_eq!(r.applied().last().unwrap(), &Rig::flat(20));

        fan.restore();
        assert_eq!(r.applied().last().unwrap(), &ORIGINAL.to_vec());
        assert_eq!(r.fan().zero.get(), 1);
        let writes = r.applied().len();
        fan.restore();
        assert_eq!(r.applied().len(), writes, "second restore does nothing");

        fan.set_percent(55.0).unwrap();
        assert_eq!(r.applied().len(), writes + 1, "written again after restore");
        drop(fan);
        assert_eq!(
            r.applied().last().unwrap(),
            &ORIGINAL.to_vec(),
            "drop restores"
        );
        r.assert_released();
        assert_eq!(
            TERMINATED.with(Cell::get),
            1,
            "ADLX terminated with the last fan"
        );
    }

    #[test]
    fn untouched_fan_is_never_written() {
        let r = rig(1, 1);
        drop(AdlxFan::open(r.gpu, &r.adlx()).unwrap());
        assert!(r.applied().is_empty());
        assert_eq!(r.fan().zero_calls.get(), 0);
        r.assert_released();
    }

    #[test]
    fn card_without_manual_fan_tuning_stays_read_only() {
        let r = rig(0, 1);
        let adlx = r.adlx();
        assert!(AdlxFan::open(r.gpu, &adlx).is_none());
        assert_eq!(refs::<()>(r.gpu), 0, "GPU released");
        assert_eq!(refs::<Fan>(r.fan), 1);
        drop(adlx);
        assert_eq!(refs::<Tuning>(r.tuning), 0);
    }

    #[test]
    fn without_zero_rpm_support_zero_percent_is_the_minimum() {
        let r = rig(1, 0);
        let mut fan = AdlxFan::open(r.gpu, &r.adlx()).unwrap();
        fan.set_percent(0.0).unwrap();
        assert_eq!(r.fan().zero_calls.get(), 0);
        assert_eq!(r.applied(), [Rig::flat(20)]);
        drop(fan);
        r.assert_released();
    }

    #[test]
    fn refused_zero_rpm_does_not_block_the_curve() {
        let r = rig(1, 1);
        r.fan().zero_result.set(9);
        let mut fan = AdlxFan::open(r.gpu, &r.adlx()).unwrap();
        fan.set_percent(60.0).unwrap();
        fan.set_percent(61.0).unwrap();
        assert_eq!(r.applied(), [Rig::flat(60), Rig::flat(61)]);
        assert_eq!(r.fan().zero_calls.get(), 1, "not retried every tick");
        drop(fan);
        r.assert_released();
    }

    #[test]
    fn driver_error_is_reported_and_retried() {
        let r = rig(1, 0);
        let mut fan = AdlxFan::open(r.gpu, &r.adlx()).unwrap();
        r.fan().apply_result.set(9);
        assert!(fan.set_percent(70.0).is_err());
        r.fan().apply_result.set(0);
        fan.set_percent(70.0).unwrap();
        assert_eq!(r.applied().len(), 2);
        drop(fan);
        r.assert_released();
    }

    #[test]
    fn gpus_are_matched_by_name_then_order() {
        let mut gpus = vec![
            Some(((), "AMD Radeon(TM) Graphics".to_owned())),
            Some(((), "AMD Radeon RX 5700 XT".to_owned())),
        ];
        let i = pick(&gpus, " AMD Radeon RX 5700 XT ").unwrap();
        assert_eq!(i, 1);
        gpus[i] = None;
        assert_eq!(pick(&gpus, "AMD Radeon RX 6600"), Some(0));
        gpus[0] = None;
        assert_eq!(pick(&gpus, "AMD Radeon RX 6600"), None);
    }
}
