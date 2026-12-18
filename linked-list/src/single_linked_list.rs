pub struct Node {
    value: i32,
    node: Option<Box<Node>>,
}

pub struct SingleLinkedList {
    head: Option<Box<Node>>,
}

impl SingleLinkedList {
    fn new() -> Self {
        SingleLinkedList { head: None }
    }

    fn insert_last(&mut self, val: i32) {
        let last_node = Box::new(Node {
            value: val,
            node: None,
        });

        if self.head.is_none() {
            self.head = Some(last_node);
            return;
        }

        let mut last_pointer = self.head.as_mut().unwrap();

        loop {
            if last_pointer.node.is_none() {
                last_pointer.node = Some(last_node);
                break;
            }
            last_pointer = last_pointer.node.as_mut().unwrap();
        }
    }

    fn insert_front(&mut self, val: i32) {
        if self.head.is_none() {
            self.head = Some(Box::new(Node {
                value: val,
                node: None,
            }));
            return;
        }

        let mut new_front_node = Box::new(Node {
            value: val,
            node: None,
        });

        let tem = self.head.take().unwrap();
        new_front_node.node = Some(tem);
        self.head = Some(new_front_node);
    }

    fn insert_front2(&mut self, val: i32) {
        let new_head = Box::new(Node {
            value: val,
            node: self.head.take(),
        });

        self.head = Some(new_head);
    }

    fn pop_last(&mut self) -> Option<i32> {
        if self.head.is_none() {
            return None;
        }

        if self.head.as_ref().unwrap().node.is_none() {
            let val = self.head.as_ref().unwrap().value;
            self.head = None;
            return Some(val);
        }

        let mut first_ptr = self.head.as_ref();

        while first_ptr.as_ref().unwrap().node.is_some() {
            first_ptr = first_ptr.as_ref().unwrap().node.as_ref();
        }
        None
    }
}
