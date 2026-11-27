//! Tumpukan urungkan yang bisa digabung: Takeoff dan Progres menyimpan langkahnya sendiri,
//! tetapi tiap langkah diberi nomor urut bersama sehingga satu Ctrl+Z membatalkan yang paling
//! baru, di mana pun terjadinya.

use std::cell::Cell;

thread_local! {
    /// Naik tiap ada langkah baru di tumpukan mana pun. Per utas: data hanya diubah dari
    /// utas antarmuka, dan tes yang berjalan bersamaan tidak saling mengganggu.
    static PUSHED: Cell<u64> = const { Cell::new(0) };
}

fn pushed() -> u64 {
    PUSHED.get()
}

pub struct Stack<T> {
    /// (nomor urut, langkah)
    undo: Vec<(u64, T)>,
    /// (nomor urut, jumlah langkah baru saat diurungkan, langkah)
    redo: Vec<(u64, u64, T)>,
}

impl<T> Default for Stack<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> Stack<T> {
    pub fn push(&mut self, step: T) {
        let order = pushed() + 1;
        PUSHED.set(order);
        self.undo.push((order, step));
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Nomor urut langkah yang akan diurungkan.
    pub fn undo_order(&self) -> Option<u64> {
        self.undo.last().map(|&(order, _)| order)
    }

    /// Nomor urut langkah yang bisa diulangi. Hangus bila sejak diurungkan ada langkah baru
    /// di tumpukan mana pun.
    pub fn redo_order(&self) -> Option<u64> {
        let now = pushed();
        self.redo
            .last()
            .filter(|(_, at, _)| *at == now)
            .map(|&(order, ..)| order)
    }

    /// Urungkan (`forward = false`) atau ulangi satu langkah.
    pub fn step<R>(&mut self, forward: bool, apply: impl FnOnce(&mut T) -> R) -> Option<R> {
        if forward {
            self.redo_order()?;
            let (order, _, mut step) = self.redo.pop()?;
            let result = apply(&mut step);
            self.undo.push((order, step));
            Some(result)
        } else {
            let (order, mut step) = self.undo.pop()?;
            let result = apply(&mut step);
            self.redo.push((order, pushed(), step));
            Some(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_step_wins_and_new_step_voids_redo_elsewhere() {
        let (mut a, mut b) = (Stack::default(), Stack::default());
        a.push(1);
        b.push(2);
        assert!(b.undo_order() > a.undo_order());
        b.step(false, |_| ());
        a.step(false, |_| ());
        // Yang terakhir diurungkan (lebih lama) diulangi lebih dulu.
        assert!(a.redo_order() < b.redo_order());
        assert_eq!(a.step(true, |&mut v| v), Some(1));
        b.push(3);
        a.step(false, |_| ());
        assert!(a.redo_order().is_some());
        b.push(4);
        assert!(a.redo_order().is_none());
        assert_eq!(a.step(true, |&mut v| v), None);
    }
}
