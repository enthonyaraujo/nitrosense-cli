//! Local, thread-bound COM connection to the firmware's ACPI WMI instance.
use crate::control::AppResult;
use std::{mem, ptr::null_mut, slice};
use winapi::um::{combaseapi::*, oaidl::VARIANT, oleauto::*, wbemcli::*};

fn check(hr: i32, name: &str) -> AppResult<()> {
    match hr as u32 {
        0 => Ok(()),
        0x80041003 | 0x80070005 => Err(format!(
            "Access denied ({name}). Run in an administrator terminal."
        )),
        0x40004 => Err(format!("{name} timed out. Check hardware before retrying.")),
        _ => Err(format!("{name} failed (0x{hr:08X}).")),
    }
}

struct Bstr(*mut u16);
impl Bstr {
    fn new(s: &str) -> AppResult<Self> {
        let v: Vec<_> = s.encode_utf16().collect();
        let ptr = unsafe { SysAllocStringLen(v.as_ptr(), v.len() as u32) };
        if ptr.is_null() {
            return Err("Cannot allocate COM string.".into());
        }
        Ok(Self(ptr))
    }
}
impl Drop for Bstr {
    fn drop(&mut self) {
        unsafe { SysFreeString(self.0) }
    }
}

// Each successful COM out parameter transfers one reference.
struct Com<T>(*mut T);
impl<T> Com<T> {
    unsafe fn out(name: &str, call: impl FnOnce(*mut *mut T) -> i32) -> AppResult<Self> {
        let mut ptr = null_mut();
        check(call(&mut ptr), name)?;
        if ptr.is_null() {
            return Err(format!("{name} returned no object."));
        }
        Ok(Self(ptr))
    }
}
impl<T> Drop for Com<T> {
    fn drop(&mut self) {
        unsafe {
            (*(self.0 as *mut winapi::um::unknwnbase::IUnknown)).Release();
        }
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub enum Input {
    Byte(u8),
    Word(u32),
    Long(u64),
    Zeros(u32),
}
struct Variant(VARIANT);
impl Drop for Variant {
    fn drop(&mut self) {
        unsafe {
            VariantClear(&mut self.0);
        }
    }
}
impl Variant {
    fn empty() -> Self {
        Self(unsafe { mem::zeroed() })
    }
    fn input(input: &Input) -> AppResult<Self> {
        let mut v = Self::empty();
        unsafe {
            let data = v.0.n1.n2_mut();
            match *input {
                Input::Byte(n) => {
                    data.vt = 17;
                    *data.n3.bVal_mut() = n;
                }
                Input::Word(n) => {
                    data.vt = 3;
                    *data.n3.lVal_mut() = n as i32;
                }
                // WMI represents CIM_UINT64 as a decimal BSTR.
                Input::Long(n) => {
                    let s = Bstr::new(&n.to_string())?;
                    data.vt = 8;
                    *data.n3.bstrVal_mut() = s.0;
                    mem::forget(s);
                }
                Input::Zeros(len) => {
                    let a = SafeArrayCreateVector(17, 0, len);
                    if a.is_null() {
                        return Err("Cannot allocate firmware buffer.".into());
                    }
                    data.vt = 0x2011;
                    *data.n3.parray_mut() = a;
                }
            }
        }
        Ok(v)
    }
}
pub struct Reply(Com<IWbemClassObject>);
impl Reply {
    fn get(&self, name: &str) -> AppResult<Variant> {
        let mut v = Variant::empty();
        unsafe {
            check(
                (*self.0 .0).Get(Bstr::new(name)?.0, 0, &mut v.0, null_mut(), null_mut()),
                name,
            )?;
        }
        Ok(v)
    }
    pub fn number(&self, name: &str) -> AppResult<u64> {
        let v = self.get(name)?;
        unsafe {
            let n = v.0.n1.n2();
            match n.vt {
                17 => Ok(*n.n3.bVal() as u64),
                3 | 19 => Ok(*n.n3.ulVal() as u64),
                18 => Ok(*n.n3.uiVal() as u64),
                21 => Ok(*n.n3.ullVal()),
                8 => {
                    let s = *n.n3.bstrVal();
                    if !s.is_null() {
                        let value = String::from_utf16_lossy(slice::from_raw_parts(
                            s,
                            SysStringLen(s) as usize,
                        ));
                        return value
                            .parse()
                            .map_err(|_| format!("Invalid number in {name}."));
                    }
                    Err(format!("Null {name}."))
                }
                vt => Err(format!("Unexpected type {vt} for {name}.")),
            }
        }
    }
    pub fn bytes(&self, name: &str) -> AppResult<Vec<u8>> {
        let v = self.get(name)?;
        unsafe {
            let d = v.0.n1.n2();
            if d.vt != 0x2011 {
                return Err(format!("Invalid array in {name}."));
            }
            let a = *d.n3.parray();
            if a.is_null() || (*a).cDims != 1 || (*a).cbElements != 1 {
                return Err("Invalid firmware array.".into());
            }
            let len = (*a).rgsabound[0].cElements as usize;
            if !(1..=256).contains(&len) {
                return Err("Invalid firmware array size.".into());
            }
            let mut raw = null_mut();
            check(SafeArrayAccessData(a, &mut raw), name)?;
            let bytes = slice::from_raw_parts(raw as *const u8, len).to_vec();
            check(SafeArrayUnaccessData(a), name)?;
            Ok(bytes)
        }
    }
}

pub struct Wmi {
    instance: String,
    svc: Com<IWbemServices>,
    // Must outlive the service pointer, including during unwinding.
    _apt: Apartment,
}
impl Wmi {
    pub fn open(instance: &str) -> AppResult<Self> {
        unsafe {
            let hr = CoInitializeEx(null_mut(), 0);
            if hr < 0 {
                check(hr, "COM")?
            }
            let apt = Apartment;
            let locator = Com::<IWbemLocator>::out("WMI locator", |out| {
                CoCreateInstance(
                    &CLSID_WbemLocator,
                    null_mut(),
                    1,
                    &IID_IWbemLocator,
                    out as _,
                )
            })?;
            let ns = Bstr::new(r"ROOT\WMI")?;
            let svc = Com::out("ROOT\\WMI", |out| {
                (*locator.0).ConnectServer(
                    ns.0,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    128,
                    null_mut(),
                    null_mut(),
                    out,
                )
            })?;
            check(
                CoSetProxyBlanket(svc.0 as _, 10, 0, null_mut(), 3, 3, null_mut(), 0),
                "WMI security",
            )?;
            Ok(Self {
                instance: instance.replace('\\', r"\\"),
                svc,
                _apt: apt,
            })
        }
    }

    pub fn invoke(&self, class: &str, method: &str, args: &[(&str, Input)]) -> AppResult<Reply> {
        let path = Bstr::new(&format!(r#"{class}.InstanceName="{}""#, self.instance))?;
        let key = Bstr::new(class)?;
        let name = Bstr::new(method)?;
        unsafe {
            let svc = &*self.svc.0;
            let cls = Com::out(class, |out| {
                svc.GetObject(key.0, 0, null_mut(), out, null_mut())
            })?;
            let spec = Com::out(method, |out| (*cls.0).GetMethod(name.0, 0, out, null_mut()))?;
            let input = Com::out(method, |out| (*spec.0).SpawnInstance(0, out))?;
            for (field, arg) in args {
                let mut v = Variant::input(arg)?;
                check((*input.0).Put(Bstr::new(field)?.0, 0, &mut v.0, 0), field)?;
            }
            // WBEM_FLAG_RETURN_IMMEDIATELY, then wait at most six seconds for the result.
            let pending = Com::out(method, |out| {
                svc.ExecMethod(path.0, name.0, 16, null_mut(), input.0, null_mut(), out)
            })?;
            let reply = Com::out(method, |out| (*pending.0).GetResultObject(6000, out))?;
            Ok(Reply(reply))
        }
    }
}
