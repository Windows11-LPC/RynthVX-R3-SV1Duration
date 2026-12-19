use eframe::egui::*;

pub fn register_child(ctx: &Context, parent: LayerId, child: LayerId) {
    ctx.set_sublayer(parent, child);
    ctx.data_mut(|data| data.insert_temp(child.id.with("popup-parent-layer"), parent));
}

pub fn contains_pointer(response: &Response) -> bool {
    let Some(position) = response.ctx.pointer_interact_pos() else {
        return false;
    };
    let Some(mut layer) = response.ctx.layer_id_at(position) else {
        return false;
    };
    if layer == response.layer_id {
        return response.rect.contains(position);
    }
    for _ in 0..16 {
        let Some(parent) = response
            .ctx
            .data(|data| data.get_temp::<LayerId>(layer.id.with("popup-parent-layer")))
        else {
            return false;
        };
        if parent == response.layer_id {
            return true;
        }
        layer = parent;
    }
    false
}

pub fn released_outside(response: &Response) -> bool {
    response.ctx.input(|input| input.pointer.any_released()) && !contains_pointer(response)
}
