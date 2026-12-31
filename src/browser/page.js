clearInterval(window.tgbot?.timer);
window.tgbot = new (class {
  constructor() {
    this.look = null;
    this.since = performance.now();
    this.timer = setInterval(() => this.stillFor(), 100);
  }

  bubbles() {
    return [...document.querySelectorAll('.bubble[data-mid]')];
  }

  stillFor() {
    const look = this.bubbles().flatMap(bubble => {
      const { left, top, right, bottom } = bubble.getBoundingClientRect();
      return bottom > 0 && top < innerHeight ? [bubble.dataset.mid, left, top, right, bottom, bubble.innerText] : [];
    }).join();
    const now = performance.now();
    if (look !== this.look) Object.assign(this, { look, since: now });
    return now - this.since;
  }

  area(bubble) {
    const chat = bubble.closest('.chat');
    const edges = selector => [...chat.querySelectorAll(selector)].map(part => part.getBoundingClientRect()).find(box => box.height);
    const view = edges('.bubbles-viewport');
    return {
      top: view?.top ?? edges('.topbar')?.bottom ?? 0,
      bottom: view?.bottom ?? edges('.chat-input')?.top ?? innerHeight,
    };
  }

  span({ peer, first, last, tallest }) {
    const sameChat = this.bubbles().filter(bubble => bubble.dataset.peerId === peer);
    const end = sameChat.find(bubble => bubble.dataset.mid === last);
    if (!end) return null;
    const { left, top: endTop, right, bottom } = end.getBoundingClientRect();
    const boxes = sameChat
      .filter(bubble => Number(bubble.dataset.mid) >= Number(first) && Number(bubble.dataset.mid) < Number(last))
      .map(bubble => ({ bubble, top: bubble.getBoundingClientRect().top }))
      .filter(({ top }) => top < endTop && bottom - top <= tallest);
    return { end, bubbles: [end, ...boxes.map(box => box.bubble)], left, right, bottom, top: Math.min(endTop, ...boxes.map(box => box.top)) };
  }

  ready(shot) {
    const now = performance.now();
    if (this.shot !== shot.turn) Object.assign(this, { shot: shot.turn, asked: now, moved: false });
    const still = this.stillFor();
    const span = this.span(shot);
    if (!span) {
      if (!this.moved && now - this.asked > 400) {
        this.moved = true;
        location.hash = shot.hash;
      }
      return false;
    }
    if (still < shot.still || span.left < 0 || span.right > innerWidth + 1) return false;
    const area = this.area(span.end);
    const fits = span.bottom - span.top <= area.bottom - area.top;
    const hidden = span.bottom > area.bottom + 1 || (fits && span.top < area.top - 1);
    if (hidden && !this.scrolled) {
      this.scrolled = true;
      span.end.closest('.scrollable-y').scrollTop += span.bottom - area.bottom + 4;
      return false;
    }
    this.scrolled = false;
    return document.fonts.status === 'loaded'
      && span.bubbles.every(bubble => [...bubble.querySelectorAll('img')].every(image => image.complete));
  }

  uncover(bubbles) {
    const boxes = bubbles.map(bubble => bubble.getBoundingClientRect());
    const covers = [...document.querySelectorAll('.bubbles-corner-button, .bubble.is-date')].filter(part => {
      const { left, top, right, bottom } = part.getBoundingClientRect();
      return boxes.some(box => left < box.right && right > box.left && top < box.bottom && bottom > box.top);
    });
    covers.forEach(part => part.style.visibility = 'hidden');
    setTimeout(() => covers.forEach(part => part.style.visibility = ''), 1000);
  }

  frame(shot) {
    document.getElementById('tgbot-frame')?.remove();
    const span = this.span(shot);
    const area = this.area(span.end);
    const missing = Math.ceil(span.bottom - span.top - (area.bottom - area.top));
    if (missing > 0 && shot.mayGrow) throw new Error(`needs height ${innerHeight + missing + 16};`);
    this.uncover(span.bubbles);
    const top = Math.max(span.top - 3, area.top);
    const bottom = Math.min(span.bottom + 3, area.bottom);
    const frame = document.createElement('div');
    frame.id = 'tgbot-frame';
    frame.style.cssText = `position:fixed;pointer-events:none;left:${span.left}px;top:${top}px;width:${span.right - span.left}px;height:${bottom - top}px`;
    document.body.append(frame);
  }
})();
