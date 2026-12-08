//! X11 F9 push-to-talk. The grab belongs to the daemon's X connection;
//! closing that connection releases it, including on process termination.
use anyhow::{bail, Result};
use std::os::raw::{c_char,c_int,c_long,c_uint,c_ulong,c_void};
use std::sync::atomic::{AtomicBool,Ordering};
type Display=c_void;
type ErrorHandler=Option<unsafe extern "C" fn(*mut Display,*mut c_void)->c_int>;
static X_ERROR:AtomicBool=AtomicBool::new(false);
unsafe extern "C" fn capture_error(_: *mut Display,_:*mut c_void)->c_int {
    X_ERROR.store(true,Ordering::SeqCst); 0
}
#[repr(C)]
struct KeyEvent {
    kind:c_int,serial:c_ulong,send_event:c_int,display:*mut Display,
    window:c_ulong,root:c_ulong,subwindow:c_ulong,time:c_ulong,
    x:c_int,y:c_int,x_root:c_int,y_root:c_int,state:c_uint,keycode:c_uint,same_screen:c_int,
}
#[link(name="X11")]
extern "C" {
    fn XOpenDisplay(name:*const c_char)->*mut Display;
    fn XCloseDisplay(d:*mut Display)->c_int;
    fn XDefaultRootWindow(d:*mut Display)->c_ulong;
    fn XStringToKeysym(name:*const c_char)->c_ulong;
    fn XKeysymToKeycode(d:*mut Display,sym:c_ulong)->u8;
    fn XkbSetDetectableAutoRepeat(d:*mut Display,detectable:c_int,supported:*mut c_int)->c_int;
    fn XSetErrorHandler(handler:ErrorHandler)->ErrorHandler;
    fn XGrabKey(d:*mut Display,key:c_int,mods:c_uint,window:c_ulong,owner:c_int,pointer_mode:c_int,keyboard_mode:c_int)->c_int;
    fn XUngrabKey(d:*mut Display,key:c_int,mods:c_uint,window:c_ulong)->c_int;
    fn XSync(d:*mut Display,discard:c_int)->c_int;
    fn XPending(d:*mut Display)->c_int;
    fn XNextEvent(d:*mut Display,event:*mut c_void)->c_int;
}
const ANY_MODIFIER:c_uint=1<<15;
const KEY_PRESS:c_int=2;
const KEY_RELEASE:c_int=3;

pub struct Keyboard { display:*mut Display, root:c_ulong, key:u8 }
impl Keyboard {
    // Construct, poll and drop on the same dedicated control thread.
    pub fn grab()->Result<Self> {
        unsafe {
            let display=XOpenDisplay(std::ptr::null());
            if display.is_null(){bail!("Cannot open X11 display for F9");}
            let root=XDefaultRootWindow(display);
            let key=XKeysymToKeycode(display,XStringToKeysym(b"F9\0".as_ptr().cast()));
            let mut supported=0;
            if key==0 || XkbSetDetectableAutoRepeat(display,1,&mut supported)==0 || supported==0 {
                XCloseDisplay(display); bail!("F9 or detectable X11 key repeat unavailable");
            }
            XSync(display,0);
            X_ERROR.store(false,Ordering::SeqCst);
            let previous=XSetErrorHandler(Some(capture_error));
            // Any modifier includes NumLock/CapsLock. Fail rather than steal an existing binding.
            XGrabKey(display,key as c_int,ANY_MODIFIER,root,0,1,1);
            XSync(display,0);
            XSetErrorHandler(previous);
            if X_ERROR.load(Ordering::SeqCst) {
                XCloseDisplay(display); bail!("Cannot register F9: another application may own it");
            }
            Ok(Self{display,root,key})
        }
    }
    pub fn next_edge(&self)->Option<bool> {
        unsafe {
            while XPending(self.display)>0 {
                // XEvent is a C union padded to 24 longs by Xlib.
                let mut event=[0 as c_long;24];
                XNextEvent(self.display,event.as_mut_ptr().cast());
                let kind=*event.as_ptr().cast::<c_int>();
                if kind==KEY_PRESS || kind==KEY_RELEASE {
                    let key=&*event.as_ptr().cast::<KeyEvent>();
                    if key.keycode==self.key as c_uint {return Some(kind==KEY_PRESS);}
                }
            }
        }
        None
    }
}
impl Drop for Keyboard {
    fn drop(&mut self){unsafe{
        XUngrabKey(self.display,self.key as c_int,ANY_MODIFIER,self.root);
        XCloseDisplay(self.display);
    }}
}
#[derive(Default)]
pub struct KeyLatch { down:bool, accepted:bool }
impl KeyLatch {
    pub fn owns_recording(&self)->bool { self.down && self.accepted }
    // A repeated press never starts a second recording. Release only stops a
    // recording for which this physical press successfully queued a start.
    pub fn edge(&mut self,pressed:bool,mut start:impl FnMut()->bool,mut stop:impl FnMut()){
        if pressed {
            if !self.down {self.down=true;self.accepted=start();}
        } else if self.down {
            self.down=false;
            if std::mem::take(&mut self.accepted){stop();}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test] fn repeat_and_release_are_paired(){
        let mut l=KeyLatch::default();let starts=Cell::new(0);let stops=Cell::new(0);
        for edge in [false,true,true,true,false,false,true,false] {
            l.edge(edge,||{starts.set(starts.get()+1);true},||stops.set(stops.get()+1));
        }
        assert_eq!((starts.get(),stops.get()),(2,2));
    }
    #[test] fn rejected_start_does_not_stop_other_session(){
        let mut l=KeyLatch::default();l.edge(true,||false,||panic!("unexpected stop"));
        l.edge(false,||false,||panic!("unexpected stop"));
    }
    #[test] fn x11_grab_conflict_and_release(){
        if std::env::var_os("LITEFLOW_TEST_X11").is_none(){return;}
        let first=Keyboard::grab().unwrap();
        assert!(Keyboard::grab().is_err());
        drop(first);
        assert!(Keyboard::grab().is_ok());
    }
}
