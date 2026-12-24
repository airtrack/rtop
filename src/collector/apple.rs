//! Apple Silicon and macOS hardware telemetry via `IOReport`, `AppleSMC`, `IOAccelerator`, and `IOKit`.
//!
//! All data sources operate without root/`sudo` privileges and degrade gracefully when
//! running inside restricted sandboxes or on non-Apple-Silicon Macs.

#[cfg(target_os = "macos")]
mod imp {
    use std::collections::HashMap;
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::time::Instant;

    type CFTypeRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFMutableDictionaryRef = *mut c_void;
    type CFArrayRef = *const c_void;
    type CFDataRef = *const c_void;
    type CFNumberRef = *const c_void;
    type CFBooleanRef = *const c_void;
    type IOReportSubscriptionRef = *const c_void;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CF_NUMBER_SINT64_TYPE: c_int = 4;
    const K_CF_NUMBER_FLOAT64_TYPE: c_int = 6;
    const K_IO_RETURN_SUCCESS: c_int = 0;

    const KERNEL_INDEX_SMC: u32 = 2;
    const SMC_CMD_READ_BYTES: u8 = 5;
    const SMC_CMD_READ_KEYINFO: u8 = 9;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFDictionaryGetTypeID() -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFDataGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFBooleanGetTypeID() -> usize;

        fn CFStringCreateWithBytes(
            alloc: CFAllocatorRef,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external: u8,
        ) -> CFStringRef;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;

        fn CFDictionaryCreateMutableCopy(
            allocator: CFAllocatorRef,
            capacity: isize,
            the_dict: CFDictionaryRef,
        ) -> CFMutableDictionaryRef;
        fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: *const c_void) -> *const c_void;

        fn CFArrayGetCount(the_array: CFArrayRef) -> isize;
        fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: isize) -> *const c_void;

        fn CFDataGetLength(the_data: CFDataRef) -> isize;
        fn CFDataGetBytePtr(the_data: CFDataRef) -> *const u8;

        fn CFNumberGetValue(number: CFNumberRef, the_type: c_int, value_ptr: *mut c_void) -> u8;
        fn CFBooleanGetValue(boolean: CFBooleanRef) -> u8;
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
        fn IOServiceGetMatchingServices(
            main_port: u32,
            matching: CFDictionaryRef,
            existing: *mut u32,
        ) -> c_int;
        fn IOIteratorNext(iterator: u32) -> u32;
        fn IOObjectRelease(object: u32) -> c_int;
        fn IORegistryEntryGetName(entry: u32, name: *mut c_char) -> c_int;
        fn IORegistryEntryCreateCFProperty(
            entry: u32,
            key: CFStringRef,
            allocator: CFAllocatorRef,
            options: u32,
        ) -> CFTypeRef;
        fn IOServiceOpen(service: u32, owning_task: u32, r#type: u32, connect: *mut u32) -> c_int;
        fn IOServiceClose(connect: u32) -> c_int;
        fn IOConnectCallStructMethod(
            connection: u32,
            selector: u32,
            input_struct: *const c_void,
            input_struct_cnt: usize,
            output_struct: *mut c_void,
            output_struct_cnt: *mut usize,
        ) -> c_int;
    }

    #[link(name = "IOReport", kind = "dylib")]
    unsafe extern "C" {
        fn IOReportCopyChannelsInGroup(
            group: CFStringRef,
            subgroup: CFStringRef,
            a: u64,
            b: u64,
            c: u64,
        ) -> CFDictionaryRef;
        fn IOReportMergeChannels(a: CFMutableDictionaryRef, b: CFDictionaryRef, nil: CFTypeRef);
        fn IOReportCreateSubscription(
            a: *const c_void,
            channels: CFMutableDictionaryRef,
            sub_channels: *mut CFMutableDictionaryRef,
            channel_id: u64,
            b: CFTypeRef,
        ) -> IOReportSubscriptionRef;
        fn IOReportCreateSamples(
            sub: IOReportSubscriptionRef,
            channels: CFMutableDictionaryRef,
            a: CFTypeRef,
        ) -> CFDictionaryRef;
        fn IOReportCreateSamplesDelta(
            s1: CFDictionaryRef,
            s2: CFDictionaryRef,
            a: CFTypeRef,
        ) -> CFDictionaryRef;
        fn IOReportChannelGetGroup(item: CFDictionaryRef) -> CFStringRef;
        fn IOReportChannelGetSubGroup(item: CFDictionaryRef) -> CFStringRef;
        fn IOReportChannelGetChannelName(item: CFDictionaryRef) -> CFStringRef;
        fn IOReportChannelGetUnitLabel(item: CFDictionaryRef) -> CFStringRef;
        fn IOReportSimpleGetIntegerValue(item: CFDictionaryRef, idx: c_int) -> i64;
        fn IOReportStateGetCount(item: CFDictionaryRef) -> c_int;
        fn IOReportStateGetNameForIndex(item: CFDictionaryRef, idx: c_int) -> CFStringRef;
        fn IOReportStateGetResidency(item: CFDictionaryRef, idx: c_int) -> i64;
    }

    unsafe extern "C" {
        fn mach_task_self() -> u32;
    }

    /// Owned RAII handle for a CoreFoundation object.
    struct CfOwned(CFTypeRef);

    impl CfOwned {
        fn new(ptr: CFTypeRef) -> Option<Self> {
            if ptr.is_null() { None } else { Some(Self(ptr)) }
        }

        fn as_ptr(&self) -> CFTypeRef {
            self.0
        }
    }

    impl Drop for CfOwned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    /// Owned RAII handle for an IOKit registry object or iterator.
    struct IoObj(u32);

    impl IoObj {
        fn new(handle: u32) -> Option<Self> {
            if handle == 0 {
                None
            } else {
                Some(Self(handle))
            }
        }
    }

    impl Drop for IoObj {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe { IOObjectRelease(self.0) };
            }
        }
    }

    fn cf_str(s: &str) -> Option<CfOwned> {
        let ptr = unsafe {
            CFStringCreateWithBytes(
                kCFAllocatorDefault,
                s.as_ptr(),
                s.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        };
        CfOwned::new(ptr)
    }

    fn cf_str_to_string(ptr: CFStringRef) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        unsafe {
            if CFGetTypeID(ptr) != CFStringGetTypeID() {
                return None;
            }
            let mut buf = [0u8; 256];
            if CFStringGetCString(
                ptr,
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            ) == 0
            {
                return None;
            }
            CStr::from_bytes_until_nul(&buf)
                .ok()
                .map(|c| c.to_string_lossy().to_string())
        }
    }

    fn cf_dict_get_i64(dict: CFDictionaryRef, key: &str) -> Option<i64> {
        let key_cf = cf_str(key)?;
        unsafe {
            let val = CFDictionaryGetValue(dict, key_cf.as_ptr());
            if val.is_null() || CFGetTypeID(val) != CFNumberGetTypeID() {
                return None;
            }
            let mut out: i64 = 0;
            if CFNumberGetValue(val, K_CF_NUMBER_SINT64_TYPE, (&mut out as *mut i64).cast()) != 0 {
                Some(out)
            } else {
                None
            }
        }
    }

    fn cf_dict_get_f64(dict: CFDictionaryRef, key: &str) -> Option<f64> {
        let key_cf = cf_str(key)?;
        unsafe {
            let val = CFDictionaryGetValue(dict, key_cf.as_ptr());
            if val.is_null() || CFGetTypeID(val) != CFNumberGetTypeID() {
                return None;
            }
            let mut out: f64 = 0.0;
            if CFNumberGetValue(val, K_CF_NUMBER_FLOAT64_TYPE, (&mut out as *mut f64).cast()) != 0 {
                Some(out)
            } else {
                None
            }
        }
    }

    fn cf_prop_i64(entry: u32, key: &str) -> Option<i64> {
        let key_cf = cf_str(key)?;
        let prop = CfOwned::new(unsafe {
            IORegistryEntryCreateCFProperty(entry, key_cf.as_ptr(), kCFAllocatorDefault, 0)
        })?;
        unsafe {
            if CFGetTypeID(prop.as_ptr()) != CFNumberGetTypeID() {
                return None;
            }
            let mut out: i64 = 0;
            if CFNumberGetValue(
                prop.as_ptr(),
                K_CF_NUMBER_SINT64_TYPE,
                (&mut out as *mut i64).cast(),
            ) != 0
            {
                Some(out)
            } else {
                None
            }
        }
    }

    fn cf_prop_bool(entry: u32, key: &str) -> Option<bool> {
        let key_cf = cf_str(key)?;
        let prop = CfOwned::new(unsafe {
            IORegistryEntryCreateCFProperty(entry, key_cf.as_ptr(), kCFAllocatorDefault, 0)
        })?;
        unsafe {
            if CFGetTypeID(prop.as_ptr()) == CFBooleanGetTypeID() {
                Some(CFBooleanGetValue(prop.as_ptr()) != 0)
            } else {
                None
            }
        }
    }

    fn cf_prop_string(entry: u32, key: &str) -> Option<String> {
        let key_cf = cf_str(key)?;
        let prop = CfOwned::new(unsafe {
            IORegistryEntryCreateCFProperty(entry, key_cf.as_ptr(), kCFAllocatorDefault, 0)
        })?;
        cf_str_to_string(prop.as_ptr())
    }

    /// DVFS frequency ladders (in MHz) discovered from Apple Silicon `pmgr`.
    #[derive(Debug, Clone, Default)]
    struct DvfsTables {
        ecpu_mhz: Vec<u32>,
        pcpu_mhz: Vec<u32>,
        gpu_mhz: Vec<u32>,
    }

    fn read_dvfs_tables() -> DvfsTables {
        let mut tables = DvfsTables::default();
        let Ok(service_name) = CString::new("AppleARMIODevice") else {
            return tables;
        };

        unsafe {
            let matching = IOServiceMatching(service_name.as_ptr());
            if matching.is_null() {
                return tables;
            }
            let mut iter_raw: u32 = 0;
            if IOServiceGetMatchingServices(0, matching.cast(), &mut iter_raw)
                != K_IO_RETURN_SUCCESS
            {
                return tables;
            }
            let Some(iter) = IoObj::new(iter_raw) else {
                return tables;
            };

            while let Some(entry) = IoObj::new(IOIteratorNext(iter.0)) {
                let mut name_buf = [0i8; 128];
                if IORegistryEntryGetName(entry.0, name_buf.as_mut_ptr()) != K_IO_RETURN_SUCCESS {
                    continue;
                }
                let name = CStr::from_ptr(name_buf.as_ptr()).to_string_lossy();
                if name != "pmgr" {
                    continue;
                }

                tables.ecpu_mhz = read_voltage_states_mhz(entry.0, "voltage-states1-sram");
                tables.pcpu_mhz = read_voltage_states_mhz(entry.0, "voltage-states5-sram");
                tables.gpu_mhz = read_voltage_states_mhz(entry.0, "voltage-states9");
                break;
            }
        }

        tables
    }

    fn read_voltage_states_mhz(entry: u32, prop_name: &str) -> Vec<u32> {
        let Some(key_cf) = cf_str(prop_name) else {
            return Vec::new();
        };
        let Some(prop) = CfOwned::new(unsafe {
            IORegistryEntryCreateCFProperty(entry, key_cf.as_ptr(), kCFAllocatorDefault, 0)
        }) else {
            return Vec::new();
        };
        unsafe {
            if CFGetTypeID(prop.as_ptr()) != CFDataGetTypeID() {
                return Vec::new();
            }
            let len = CFDataGetLength(prop.as_ptr());
            let ptr = CFDataGetBytePtr(prop.as_ptr());
            if ptr.is_null() || len < 8 {
                return Vec::new();
            }
            let bytes = std::slice::from_raw_parts(ptr, len as usize);
            super::parse_voltage_states_mhz(bytes)
        }
    }

    /// Persistent `IOReport` subscription tracking sample deltas across collector ticks.
    struct IoReportSampler {
        sub: IOReportSubscriptionRef,
        channels: CFMutableDictionaryRef,
        prev_sample: Option<CfOwned>,
        prev_time: Instant,
        dvfs: DvfsTables,
    }

    // SAFETY: `IoReportSampler` is owned exclusively by the single collector thread.
    unsafe impl Send for IoReportSampler {}

    impl Drop for IoReportSampler {
        fn drop(&mut self) {
            self.prev_sample = None;
            unsafe {
                if !self.channels.is_null() {
                    CFRelease(self.channels.cast());
                }
                if !self.sub.is_null() {
                    CFRelease(self.sub);
                }
            }
        }
    }

    impl IoReportSampler {
        fn open(dvfs: DvfsTables) -> Option<Self> {
            let specs: [(&str, Option<&str>); 4] = [
                ("Energy Model", None),
                ("CPU Stats", Some("CPU Core Performance States")),
                ("CPU Stats", Some("CPU Complex Performance States")),
                ("GPU Stats", Some("GPU Performance States")),
            ];

            let mut merged: CFMutableDictionaryRef = null_mut();
            for (group, subgroup) in specs {
                let Some(g_cf) = cf_str(group) else {
                    continue;
                };
                let sg_cf = subgroup.and_then(cf_str);
                let sg_ptr = sg_cf.as_ref().map_or(null(), CfOwned::as_ptr);

                let Some(dict) = CfOwned::new(unsafe {
                    IOReportCopyChannelsInGroup(g_cf.as_ptr(), sg_ptr, 0, 0, 0)
                }) else {
                    continue;
                };

                unsafe {
                    if merged.is_null() {
                        merged =
                            CFDictionaryCreateMutableCopy(kCFAllocatorDefault, 0, dict.as_ptr());
                    } else {
                        IOReportMergeChannels(merged, dict.as_ptr(), null());
                    }
                }
            }

            if merged.is_null() {
                return None;
            }

            let mut sub_channels: CFMutableDictionaryRef = null_mut();
            let sub =
                unsafe { IOReportCreateSubscription(null(), merged, &mut sub_channels, 0, null()) };
            unsafe { CFRelease(merged.cast()) };

            if sub.is_null() || sub_channels.is_null() {
                if !sub_channels.is_null() {
                    unsafe { CFRelease(sub_channels.cast()) };
                }
                if !sub.is_null() {
                    unsafe { CFRelease(sub) };
                }
                return None;
            }

            let initial = CfOwned::new(unsafe { IOReportCreateSamples(sub, sub_channels, null()) });

            Some(Self {
                sub,
                channels: sub_channels,
                prev_sample: initial,
                prev_time: Instant::now(),
                dvfs,
            })
        }

        fn sample(&mut self) -> IoReportReading {
            let mut out = IoReportReading::default();
            let now = Instant::now();
            let dt_secs = now.duration_since(self.prev_time).as_secs_f64().max(0.05);

            let Some(curr) =
                CfOwned::new(unsafe { IOReportCreateSamples(self.sub, self.channels, null()) })
            else {
                return out;
            };

            if let Some(prev) = self.prev_sample.as_ref()
                && let Some(delta) = CfOwned::new(unsafe {
                    IOReportCreateSamplesDelta(prev.as_ptr(), curr.as_ptr(), null())
                })
            {
                self.parse_delta(delta.as_ptr(), dt_secs, &mut out);
            }

            self.prev_sample = Some(curr);
            self.prev_time = now;
            out
        }

        fn parse_delta(&self, delta: CFDictionaryRef, dt_secs: f64, out: &mut IoReportReading) {
            let Some(channels_key) = cf_str("IOReportChannels") else {
                return;
            };
            let arr = unsafe { CFDictionaryGetValue(delta, channels_key.as_ptr()) };
            if arr.is_null() || unsafe { CFGetTypeID(arr) != CFArrayGetTypeID() } {
                return;
            }

            let count = unsafe { CFArrayGetCount(arr) };
            let mut e_freq_sum = 0.0f64;
            let mut e_active_sum = 0.0f64;
            let mut e_count = 0u32;
            let mut p_freq_sum = 0.0f64;
            let mut p_active_sum = 0.0f64;
            let mut p_count = 0u32;

            for i in 0..count {
                let item = unsafe { CFArrayGetValueAtIndex(arr, i) };
                if item.is_null() || unsafe { CFGetTypeID(item) != CFDictionaryGetTypeID() } {
                    continue;
                }

                let group =
                    cf_str_to_string(unsafe { IOReportChannelGetGroup(item) }).unwrap_or_default();
                let subgroup = cf_str_to_string(unsafe { IOReportChannelGetSubGroup(item) })
                    .unwrap_or_default();
                let channel = cf_str_to_string(unsafe { IOReportChannelGetChannelName(item) })
                    .unwrap_or_default();

                match group.as_str() {
                    "Energy Model" => {
                        let unit = cf_str_to_string(unsafe { IOReportChannelGetUnitLabel(item) })
                            .unwrap_or_default();
                        let raw = unsafe { IOReportSimpleGetIntegerValue(item, 0) };
                        if let Some(watts) = super::energy_to_watts(raw, &unit, dt_secs) {
                            if channel == "CPU Energy"
                                || channel.starts_with("ECPU")
                                || channel.starts_with("PCPU")
                            {
                                // Prefer aggregate "CPU Energy" when nonzero; keep cluster sum as fallback.
                                if channel == "CPU Energy" {
                                    out.cpu_energy_agg_w = Some(watts);
                                } else {
                                    out.cpu_cluster_sum_w =
                                        Some(out.cpu_cluster_sum_w.unwrap_or(0.0) + watts);
                                }
                            } else if channel == "GPU Energy" || channel == "GPU0" {
                                out.gpu_power_w = Some(out.gpu_power_w.unwrap_or(0.0) + watts);
                            } else if channel.starts_with("ANE") {
                                out.ane_power_w = Some(out.ane_power_w.unwrap_or(0.0) + watts);
                            } else if channel.contains("DRAM") {
                                out.dram_power_w = Some(out.dram_power_w.unwrap_or(0.0) + watts);
                            }
                        }
                    }
                    "CPU Stats" if subgroup == "CPU Core Performance States" => {
                        let is_ecpu = channel.starts_with("ECPU") || channel.starts_with("EACC");
                        let is_pcpu = channel.starts_with("PCPU") || channel.starts_with("PACC");
                        if is_ecpu {
                            if let Some((mhz, active_pct)) =
                                compute_state_freq_and_residency(item, &self.dvfs.ecpu_mhz)
                            {
                                e_freq_sum += mhz as f64;
                                e_active_sum += active_pct as f64;
                                e_count += 1;
                            }
                        } else if is_pcpu
                            && let Some((mhz, active_pct)) =
                                compute_state_freq_and_residency(item, &self.dvfs.pcpu_mhz)
                        {
                            p_freq_sum += mhz as f64;
                            p_active_sum += active_pct as f64;
                            p_count += 1;
                        }
                    }
                    "GPU Stats" if subgroup == "GPU Performance States" && channel == "GPUPH" => {
                        if let Some((mhz, active_pct)) =
                            compute_state_freq_and_residency(item, &self.dvfs.gpu_mhz)
                        {
                            if mhz > 0 {
                                out.gpu_freq_mhz = Some(mhz);
                            }
                            out.gpu_active_pct = Some(active_pct);
                        }
                    }
                    _ => {}
                }
            }

            out.cpu_power_w = match (out.cpu_energy_agg_w, out.cpu_cluster_sum_w) {
                (Some(agg), _) if agg > 0.0 => Some(agg),
                (_, Some(sum)) if sum > 0.0 => Some(sum),
                (Some(agg), _) => Some(agg),
                (None, sum) => sum,
            };

            if e_count > 0 {
                out.ecpu_freq_mhz = Some((e_freq_sum / f64::from(e_count)).round() as u32);
                out.ecpu_active_pct = Some((e_active_sum / f64::from(e_count)) as f32);
            }
            if p_count > 0 {
                out.pcpu_freq_mhz = Some((p_freq_sum / f64::from(p_count)).round() as u32);
                out.pcpu_active_pct = Some((p_active_sum / f64::from(p_count)) as f32);
            }
        }
    }

    fn compute_state_freq_and_residency(
        item: CFDictionaryRef,
        dvfs_mhz: &[u32],
    ) -> Option<(u32, f32)> {
        let state_count = unsafe { IOReportStateGetCount(item) };
        if state_count <= 0 {
            return None;
        }

        let mut total_res: i64 = 0;
        let mut active_res: i64 = 0;
        let mut weighted_mhz: f64 = 0.0;
        let mut active_idx: usize = 0;

        for idx in 0..state_count {
            let name = cf_str_to_string(unsafe { IOReportStateGetNameForIndex(item, idx) })
                .unwrap_or_default();
            let res = unsafe { IOReportStateGetResidency(item, idx) }.max(0);
            total_res = total_res.saturating_add(res);

            let is_idle = matches!(name.as_str(), "IDLE" | "DOWN" | "OFF" | "INACT");
            if !is_idle {
                active_res = active_res.saturating_add(res);
                if let Some(&mhz) = dvfs_mhz.get(active_idx) {
                    weighted_mhz += f64::from(mhz) * (res as f64);
                }
                active_idx += 1;
            }
        }

        if total_res <= 0 {
            return None;
        }
        let active_pct = ((active_res as f64 / total_res as f64) * 100.0).clamp(0.0, 100.0) as f32;
        let avg_mhz = if active_res > 0 {
            (weighted_mhz / active_res as f64).round() as u32
        } else {
            dvfs_mhz.first().copied().unwrap_or(0)
        };
        Some((avg_mhz, active_pct))
    }

    #[derive(Debug, Default)]
    struct IoReportReading {
        cpu_power_w: Option<f32>,
        cpu_energy_agg_w: Option<f32>,
        cpu_cluster_sum_w: Option<f32>,
        gpu_power_w: Option<f32>,
        ane_power_w: Option<f32>,
        dram_power_w: Option<f32>,
        ecpu_freq_mhz: Option<u32>,
        ecpu_active_pct: Option<f32>,
        pcpu_freq_mhz: Option<u32>,
        pcpu_active_pct: Option<f32>,
        gpu_freq_mhz: Option<u32>,
        gpu_active_pct: Option<f32>,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SmcVers {
        major: u8,
        minor: u8,
        build: u8,
        reserved: [u8; 1],
        release: u16,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SmcPLimitData {
        version: u16,
        length: u16,
        cpu_plimit: u32,
        gpu_plimit: u32,
        mem_plimit: u32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SmcKeyInfo {
        data_size: u32,
        data_type: u32,
        data_attributes: u8,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SmcKeyData {
        key: u32,
        vers: SmcVers,
        p_limit_data: SmcPLimitData,
        key_info: SmcKeyInfo,
        result: u8,
        status: u8,
        data8: u8,
        data32: u32,
        bytes: [u8; 32],
    }

    /// Persistent `AppleSMC` IOKit connection for system power, fans, and thermal keys.
    struct SmcClient {
        conn: u32,
        key_info_cache: HashMap<[u8; 4], Option<SmcKeyInfo>>,
    }

    impl Drop for SmcClient {
        fn drop(&mut self) {
            if self.conn != 0 {
                unsafe { IOServiceClose(self.conn) };
            }
        }
    }

    impl SmcClient {
        fn open() -> Option<Self> {
            let service_name = CString::new("AppleSMC").ok()?;
            unsafe {
                let matching = IOServiceMatching(service_name.as_ptr());
                if matching.is_null() {
                    return None;
                }
                let mut iter_raw: u32 = 0;
                if IOServiceGetMatchingServices(0, matching.cast(), &mut iter_raw)
                    != K_IO_RETURN_SUCCESS
                {
                    return None;
                }
                let iter = IoObj::new(iter_raw)?;
                let device = IoObj::new(IOIteratorNext(iter.0))?;

                let mut conn: u32 = 0;
                let kr = IOServiceOpen(device.0, mach_task_self(), 0, &mut conn);
                if kr != K_IO_RETURN_SUCCESS || conn == 0 {
                    return None;
                }

                Some(Self {
                    conn,
                    key_info_cache: HashMap::new(),
                })
            }
        }

        fn call(&self, input: &SmcKeyData) -> Option<SmcKeyData> {
            let mut output: SmcKeyData = unsafe { zeroed() };
            let mut out_size = size_of::<SmcKeyData>();
            let kr = unsafe {
                IOConnectCallStructMethod(
                    self.conn,
                    KERNEL_INDEX_SMC,
                    (input as *const SmcKeyData).cast(),
                    size_of::<SmcKeyData>(),
                    (&mut output as *mut SmcKeyData).cast(),
                    &mut out_size,
                )
            };
            if kr == K_IO_RETURN_SUCCESS && output.result == 0 {
                Some(output)
            } else {
                None
            }
        }

        fn key_info(&mut self, key: [u8; 4]) -> Option<SmcKeyInfo> {
            if let Some(&cached) = self.key_info_cache.get(&key) {
                return cached;
            }
            let input = SmcKeyData {
                key: u32::from_be_bytes(key),
                data8: SMC_CMD_READ_KEYINFO,
                ..Default::default()
            };
            let info = self
                .call(&input)
                .map(|o| o.key_info)
                .filter(|k| k.data_size > 0 && k.data_size <= 32);
            self.key_info_cache.insert(key, info);
            info
        }

        fn read_f32(&mut self, key: [u8; 4]) -> Option<f32> {
            let info = self.key_info(key)?;
            let input = SmcKeyData {
                key: u32::from_be_bytes(key),
                key_info: info,
                data8: SMC_CMD_READ_BYTES,
                ..Default::default()
            };
            let out = self.call(&input)?;
            let len = (info.data_size as usize).min(32);
            super::decode_smc_value(info.data_type.to_be_bytes(), &out.bytes[..len])
        }

        fn read_system_power(&mut self) -> Option<f32> {
            // `PSTR` reports total system board power on Apple Silicon; `PDTR` on some Intel Macs.
            self.read_f32(*b"PSTR")
                .or_else(|| self.read_f32(*b"PDTR"))
                .filter(|&w| w.is_finite() && (0.0..=500.0).contains(&w))
        }

        fn read_fans(&mut self) -> Vec<crate::model::FanInfo> {
            let count = self
                .read_f32(*b"FNum")
                .map(|v| v.round().clamp(0.0, 4.0) as usize)
                .unwrap_or(0);
            let mut fans = Vec::with_capacity(count);
            for i in 0..count {
                let d = b'0' + (i as u8);
                let actual = self.read_f32([b'F', d, b'A', b'c']).unwrap_or(0.0);
                let min_rpm = self.read_f32([b'F', d, b'M', b'n']).unwrap_or(0.0);
                let max_rpm = self.read_f32([b'F', d, b'M', b'x']).unwrap_or(0.0);
                fans.push(crate::model::FanInfo {
                    index: i,
                    actual_rpm: actual.max(0.0).round() as u32,
                    min_rpm: min_rpm.max(0.0).round() as u32,
                    max_rpm: max_rpm.max(0.0).round() as u32,
                });
            }
            fans
        }

        fn read_temperatures(&mut self) -> Vec<crate::model::ThermalSensor> {
            // Candidate keys covering Apple Silicon (M1-M4) and Intel Macs.
            const KEYS: [([u8; 4], &str, crate::model::SensorKind); 16] = [
                (*b"Tp09", "CPU P-Core 1", crate::model::SensorKind::Cpu),
                (*b"Tp0T", "CPU P-Core 2", crate::model::SensorKind::Cpu),
                (*b"Tp01", "CPU Die 1", crate::model::SensorKind::Cpu),
                (*b"Tp05", "CPU Die 2", crate::model::SensorKind::Cpu),
                (*b"Te05", "CPU E-Core", crate::model::SensorKind::Cpu),
                (*b"TC0P", "CPU Proximity", crate::model::SensorKind::Cpu),
                (*b"TCXC", "CPU PECI", crate::model::SensorKind::Cpu),
                (*b"Tg05", "GPU Cluster 1", crate::model::SensorKind::Gpu),
                (*b"Tg0D", "GPU Cluster 2", crate::model::SensorKind::Gpu),
                (*b"Tg0f", "GPU Die 1", crate::model::SensorKind::Gpu),
                (*b"Tg0j", "GPU Die 2", crate::model::SensorKind::Gpu),
                (*b"Tg0L", "GPU Sensor", crate::model::SensorKind::Gpu),
                (*b"TG0P", "GPU Proximity", crate::model::SensorKind::Gpu),
                (*b"Ts0P", "SoC / Palm", crate::model::SensorKind::System),
                (*b"TB0T", "Battery 1", crate::model::SensorKind::Battery),
                (*b"TB1T", "Battery 2", crate::model::SensorKind::Battery),
            ];

            let mut out = Vec::new();
            for (key, label, kind) in KEYS {
                if let Some(c) = self.read_f32(key)
                    && c.is_finite()
                    && (10.0..=125.0).contains(&c)
                {
                    out.push(crate::model::ThermalSensor {
                        name: label.to_string(),
                        celsius: c,
                        kind,
                    });
                }
            }
            out
        }
    }

    /// Reads GPU utilization and memory statistics from IOKit's `IOAccelerator`.
    #[derive(Debug, Default)]
    struct IoAcceleratorStats {
        model: Option<String>,
        device_util_pct: Option<f32>,
        renderer_util_pct: Option<f32>,
        tiler_util_pct: Option<f32>,
        in_use_mem_bytes: Option<u64>,
        alloc_mem_bytes: Option<u64>,
    }

    fn read_io_accelerator() -> Option<IoAcceleratorStats> {
        let service_name = CString::new("IOAccelerator").ok()?;
        unsafe {
            let matching = IOServiceMatching(service_name.as_ptr());
            if matching.is_null() {
                return None;
            }
            let mut iter_raw: u32 = 0;
            if IOServiceGetMatchingServices(0, matching.cast(), &mut iter_raw)
                != K_IO_RETURN_SUCCESS
            {
                return None;
            }
            let iter = IoObj::new(iter_raw)?;
            let perf_key = cf_str("PerformanceStatistics")?;

            while let Some(entry) = IoObj::new(IOIteratorNext(iter.0)) {
                let Some(perf) = CfOwned::new(IORegistryEntryCreateCFProperty(
                    entry.0,
                    perf_key.as_ptr(),
                    kCFAllocatorDefault,
                    0,
                )) else {
                    continue;
                };
                if CFGetTypeID(perf.as_ptr()) != CFDictionaryGetTypeID() {
                    continue;
                }
                let dict = perf.as_ptr();
                let model = cf_prop_string(entry.0, "model");
                let device_util = cf_dict_get_i64(dict, "Device Utilization %")
                    .or_else(|| cf_dict_get_i64(dict, "Device Utilization"))
                    .map(|v| (v as f32).clamp(0.0, 100.0));
                let renderer_util = cf_dict_get_i64(dict, "Renderer Utilization %")
                    .map(|v| (v as f32).clamp(0.0, 100.0));
                let tiler_util = cf_dict_get_i64(dict, "Tiler Utilization %")
                    .map(|v| (v as f32).clamp(0.0, 100.0));
                let in_use = cf_dict_get_i64(dict, "In use system memory").map(|v| v.max(0) as u64);
                let alloc = cf_dict_get_i64(dict, "Alloc system memory").map(|v| v.max(0) as u64);

                return Some(IoAcceleratorStats {
                    model,
                    device_util_pct: device_util,
                    renderer_util_pct: renderer_util,
                    tiler_util_pct: tiler_util,
                    in_use_mem_bytes: in_use,
                    alloc_mem_bytes: alloc,
                });
            }
        }
        None
    }

    /// Reads laptop battery health, charge percentage, and adapter info via `AppleSmartBattery`.
    fn read_battery() -> Option<crate::model::BatteryInfo> {
        let service_name = CString::new("AppleSmartBattery").ok()?;
        unsafe {
            let matching = IOServiceMatching(service_name.as_ptr());
            if matching.is_null() {
                return None;
            }
            let mut iter_raw: u32 = 0;
            if IOServiceGetMatchingServices(0, matching.cast(), &mut iter_raw)
                != K_IO_RETURN_SUCCESS
            {
                return None;
            }
            let iter = IoObj::new(iter_raw)?;
            let entry = IoObj::new(IOIteratorNext(iter.0))?;

            let installed = cf_prop_bool(entry.0, "BatteryInstalled").unwrap_or(true);
            if !installed {
                return None;
            }
            let charge_pct = cf_prop_i64(entry.0, "CurrentCapacity")? as f32;
            let is_charging = cf_prop_bool(entry.0, "IsCharging").unwrap_or(false);
            let external_connected = cf_prop_bool(entry.0, "ExternalConnected").unwrap_or(false);
            let cycle_count = cf_prop_i64(entry.0, "CycleCount").map(|v| v.max(0) as u32);
            let design_cap = cf_prop_i64(entry.0, "DesignCapacity").unwrap_or(0);
            let raw_max_cap = cf_prop_i64(entry.0, "AppleRawMaxCapacity")
                .or_else(|| cf_prop_i64(entry.0, "NominalChargeCapacity"))
                .unwrap_or(0);
            let health_pct = if design_cap > 0 && raw_max_cap > 0 {
                Some(((raw_max_cap as f64 / design_cap as f64) * 100.0).clamp(0.0, 120.0) as f32)
            } else {
                None
            };
            let time_remaining_mins = cf_prop_i64(entry.0, "TimeRemaining")
                .filter(|&m| m > 0 && m < 65_535)
                .map(|m| m as u32);
            let temp_c = cf_prop_i64(entry.0, "Temperature")
                .filter(|&t| t > 20_000)
                .map(|t| (t as f32 / 100.0) - 273.15);

            let adapter_watts = cf_str("AdapterDetails")
                .and_then(|k| {
                    CfOwned::new(IORegistryEntryCreateCFProperty(
                        entry.0,
                        k.as_ptr(),
                        kCFAllocatorDefault,
                        0,
                    ))
                })
                .and_then(|dict| {
                    if CFGetTypeID(dict.as_ptr()) == CFDictionaryGetTypeID() {
                        cf_dict_get_f64(dict.as_ptr(), "Watts")
                            .or_else(|| cf_dict_get_i64(dict.as_ptr(), "Watts").map(|v| v as f64))
                            .map(|v| v as f32)
                    } else {
                        None
                    }
                });

            Some(crate::model::BatteryInfo {
                charge_pct: charge_pct.clamp(0.0, 100.0),
                is_charging,
                external_connected,
                cycle_count,
                health_pct,
                time_remaining_mins,
                temp_c,
                adapter_watts,
            })
        }
    }

    /// Stateful Apple hardware sampler owned by the background collector thread.
    pub struct AppleTelemetry {
        ioreport: Option<IoReportSampler>,
        smc: Option<SmcClient>,
        max_ecpu_mhz: Option<u32>,
        max_pcpu_mhz: Option<u32>,
        max_gpu_mhz: Option<u32>,
    }

    impl AppleTelemetry {
        pub fn new() -> Self {
            let dvfs = read_dvfs_tables();
            let max_ecpu_mhz = dvfs.ecpu_mhz.iter().copied().max();
            let max_pcpu_mhz = dvfs.pcpu_mhz.iter().copied().max();
            let max_gpu_mhz = dvfs.gpu_mhz.iter().copied().max();

            let ioreport = IoReportSampler::open(dvfs);
            let smc = SmcClient::open();

            Self {
                ioreport,
                smc,
                max_ecpu_mhz,
                max_pcpu_mhz,
                max_gpu_mhz,
            }
        }

        pub fn sample(
            &mut self,
            sysinfo_gpu_model: Option<&str>,
            sysinfo_gpu_util: Option<f32>,
            sysinfo_temps: &[crate::model::ThermalSensor],
        ) -> crate::model::HardwareSnapshot {
            let ir = self
                .ioreport
                .as_mut()
                .map(IoReportSampler::sample)
                .unwrap_or_default();
            let accel = read_io_accelerator();
            let system_power_w = self.smc.as_mut().and_then(SmcClient::read_system_power);
            let fans = self
                .smc
                .as_mut()
                .map(SmcClient::read_fans)
                .unwrap_or_default();
            let smc_temps = self
                .smc
                .as_mut()
                .map(SmcClient::read_temperatures)
                .unwrap_or_default();
            let battery = read_battery();

            // Combine IOHID (via sysinfo::Components) and SMC thermal readings, merging both sources.
            let mut sensors = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for s in sysinfo_temps.iter().chain(smc_temps.iter()) {
                if seen.insert(s.name.clone()) {
                    sensors.push(s.clone());
                }
            }
            sensors.sort_by(|a, b| b.celsius.total_cmp(&a.celsius));

            let cpu_temp_c = average_sensor_kind(&sensors, crate::model::SensorKind::Cpu);
            let gpu_temp_c = average_sensor_kind(&sensors, crate::model::SensorKind::Gpu);

            let gpu_model = accel
                .as_ref()
                .and_then(|a| a.model.clone())
                .or_else(|| sysinfo_gpu_model.map(ToOwned::to_owned))
                .unwrap_or_else(|| "Apple GPU".to_string());

            let gpu_util_pct = accel
                .as_ref()
                .and_then(|a| a.device_util_pct)
                .or(ir.gpu_active_pct)
                .or(sysinfo_gpu_util);

            let soc_power_w = match (ir.cpu_power_w, ir.gpu_power_w, ir.ane_power_w) {
                (None, None, None) => None,
                (c, g, a) => Some(c.unwrap_or(0.0) + g.unwrap_or(0.0) + a.unwrap_or(0.0)),
            };

            let total_power_w = system_power_w
                .or_else(|| soc_power_w.map(|soc| soc + ir.dram_power_w.unwrap_or(0.0)));

            crate::model::HardwareSnapshot {
                gpu: crate::model::GpuSnapshot {
                    model: gpu_model,
                    utilization_pct: gpu_util_pct,
                    renderer_pct: accel.as_ref().and_then(|a| a.renderer_util_pct),
                    tiler_pct: accel.as_ref().and_then(|a| a.tiler_util_pct),
                    frequency_mhz: ir.gpu_freq_mhz,
                    max_frequency_mhz: self.max_gpu_mhz,
                    in_use_memory_bytes: accel.as_ref().and_then(|a| a.in_use_mem_bytes),
                    alloc_memory_bytes: accel.as_ref().and_then(|a| a.alloc_mem_bytes),
                },
                power: crate::model::PowerSnapshot {
                    cpu_watts: ir.cpu_power_w,
                    gpu_watts: ir.gpu_power_w,
                    ane_watts: ir.ane_power_w,
                    dram_watts: ir.dram_power_w,
                    soc_watts: soc_power_w,
                    system_watts: total_power_w,
                },
                ecpu_freq_mhz: ir.ecpu_freq_mhz,
                ecpu_max_mhz: self.max_ecpu_mhz,
                ecpu_active_pct: ir.ecpu_active_pct,
                pcpu_freq_mhz: ir.pcpu_freq_mhz,
                pcpu_max_mhz: self.max_pcpu_mhz,
                pcpu_active_pct: ir.pcpu_active_pct,
                cpu_temp_c,
                gpu_temp_c,
                sensors,
                fans,
                battery,
            }
        }
    }

    impl Default for AppleTelemetry {
        fn default() -> Self {
            Self::new()
        }
    }

    fn average_sensor_kind(
        sensors: &[crate::model::ThermalSensor],
        kind: crate::model::SensorKind,
    ) -> Option<f32> {
        let mut sum = 0.0f32;
        let mut count = 0u32;
        for sensor in sensors {
            if sensor.kind == kind {
                sum += sensor.celsius;
                count += 1;
            }
        }
        if count > 0 {
            Some(sum / count as f32)
        } else {
            None
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub struct AppleTelemetry;

    impl AppleTelemetry {
        pub fn new() -> Self {
            Self
        }

        pub fn sample(
            &mut self,
            sysinfo_gpu_model: Option<&str>,
            sysinfo_gpu_util: Option<f32>,
            sysinfo_temps: &[crate::model::ThermalSensor],
        ) -> crate::model::HardwareSnapshot {
            let mut snap = crate::model::HardwareSnapshot::default();
            if let Some(m) = sysinfo_gpu_model {
                snap.gpu.model = m.to_string();
            }
            snap.gpu.utilization_pct = sysinfo_gpu_util;
            snap.sensors = sysinfo_temps.to_vec();
            snap
        }
    }
}

pub use imp::AppleTelemetry;

/// Parses `pmgr` `voltage-states*` 8-byte `(freq, voltage)` little-endian records into MHz.
pub(crate) fn parse_voltage_states_mhz(bytes: &[u8]) -> Vec<u32> {
    let mut freqs = Vec::with_capacity(bytes.len() / 8);
    for chunk in bytes.as_chunks::<8>().0 {
        let raw = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        if raw == 0 {
            continue;
        }
        let mhz = if raw > 10_000_000 {
            raw / 1_000_000
        } else if raw > 10_000 {
            raw / 1_000
        } else {
            raw
        };
        if mhz > 0 {
            freqs.push(mhz);
        }
    }
    freqs
}

/// Converts an `IOReport` energy delta and unit label into instantaneous power (Watts).
pub(crate) fn energy_to_watts(raw_energy: i64, unit_label: &str, dt_secs: f64) -> Option<f32> {
    if raw_energy < 0 || dt_secs <= 0.0 {
        return None;
    }
    let scale = match unit_label.trim() {
        "nJ" => 1e-9,
        "uJ" => 1e-6,
        "mJ" => 1e-3,
        "J" => 1.0,
        _ => return None,
    };
    let watts = (raw_energy as f64) * scale / dt_secs;
    if watts.is_finite() && (0.0..=500.0).contains(&watts) {
        Some(watts as f32)
    } else {
        None
    }
}

/// Decodes an `AppleSMC` raw byte payload according to its 4-byte SMC data type tag.
pub(crate) fn decode_smc_value(data_type: [u8; 4], bytes: &[u8]) -> Option<f32> {
    match &data_type {
        b"flt " if bytes.len() >= 4 => {
            Some(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }
        b"sp78" if bytes.len() >= 2 => {
            let raw = i16::from_be_bytes([bytes[0], bytes[1]]);
            Some(f32::from(raw) / 256.0)
        }
        b"fpe2" if bytes.len() >= 2 => {
            let raw = u16::from_be_bytes([bytes[0], bytes[1]]);
            Some(f32::from(raw) / 4.0)
        }
        b"ui8 " if !bytes.is_empty() => Some(f32::from(bytes[0])),
        b"ui16" if bytes.len() >= 2 => Some(f32::from(u16::from_be_bytes([bytes[0], bytes[1]]))),
        b"ui32" if bytes.len() >= 4 => {
            Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32)
        }
        b"ioft" if bytes.len() >= 8 => {
            let raw = u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            Some((raw as f64 / 65536.0) as f32)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voltage_states_parsing_handles_hz_and_khz() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&600_000_000u32.to_le_bytes()); // 600 MHz in Hz
        buf.extend_from_slice(&700u32.to_le_bytes());
        buf.extend_from_slice(&3_504_000u32.to_le_bytes()); // 3504 MHz in kHz
        buf.extend_from_slice(&950u32.to_le_bytes());
        assert_eq!(parse_voltage_states_mhz(&buf), vec![600, 3504]);
    }

    #[test]
    fn energy_unit_conversion() {
        let w = energy_to_watts(2_500, "mJ", 0.5).unwrap();
        assert!((w - 5.0).abs() < 0.01);
        let uw = energy_to_watts(1_500_000, "uJ", 1.0).unwrap();
        assert!((uw - 1.5).abs() < 0.01);
        assert!(energy_to_watts(-1, "mJ", 1.0).is_none());
    }

    #[test]
    fn smc_value_decoders() {
        let flt = 42.5f32.to_le_bytes();
        assert_eq!(decode_smc_value(*b"flt ", &flt), Some(42.5));

        let sp78 = (50i16 * 256).to_be_bytes();
        assert_eq!(decode_smc_value(*b"sp78", &sp78), Some(50.0));

        let fpe2 = (2000u16 * 4).to_be_bytes();
        assert_eq!(decode_smc_value(*b"fpe2", &fpe2), Some(2000.0));

        assert_eq!(decode_smc_value(*b"ui8 ", &[2]), Some(2.0));
    }

    #[test]
    #[ignore = "inspect live macOS IOReport/SMC/IOAccelerator telemetry on host hardware"]
    fn print_live_hardware_telemetry() {
        let mut hw = AppleTelemetry::new();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let snap = hw.sample(None, None, &[]);
        println!("GPU: {:#?}", snap.gpu);
        println!("Power: {:#?}", snap.power);
        println!(
            "E-CPU: {:?} / {:?} MHz ({:?}%), P-CPU: {:?} / {:?} MHz ({:?}%)",
            snap.ecpu_freq_mhz,
            snap.ecpu_max_mhz,
            snap.ecpu_active_pct,
            snap.pcpu_freq_mhz,
            snap.pcpu_max_mhz,
            snap.pcpu_active_pct
        );
        println!(
            "CPU temp: {:?}, GPU temp: {:?}, sensors: {}",
            snap.cpu_temp_c,
            snap.gpu_temp_c,
            snap.sensors.len()
        );
        println!("Fans: {:#?}", snap.fans);
        println!("Battery: {:#?}", snap.battery);
    }
}
