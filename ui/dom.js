// Building the page's elements. A string becomes a text node and an
// attribute is set by name, so no text a route gives is ever read as
// markup: no module of the page sets an element's HTML from text.

/**
 * What an element is built with: its attributes by name, and handlers of
 * its events under `on`. An attribute whose value is `false` or absent
 * is left out; `true` sets it empty.
 * @typedef {{ [name: string]: string | number | boolean | undefined | null | Handlers, on?: Handlers }} Attributes
 */

/** @typedef {{ [event: string]: (event: Event) => void }} Handlers */

/**
 * What an element holds: a node, a text, nothing, or a list of these.
 * @typedef {Node | string | null | undefined | false} One
 * @typedef {One | One[]} Child
 */

/**
 * `node` with `attributes` set and `children` appended.
 * @template {Element} E
 * @param {E} node
 * @param {Attributes} attributes
 * @param {Child[]} children
 * @returns {E}
 */
function built(node, attributes, children) {
  for (const [name, value] of Object.entries(attributes)) {
    if (typeof value === 'object' && value !== null) {
      for (const [event, handler] of Object.entries(value)) node.addEventListener(event, handler);
    } else if (value === true) {
      node.setAttribute(name, '');
    } else if (value !== false && value !== undefined && value !== null) {
      node.setAttribute(name, String(value));
    }
  }
  append(node, children);
  return node;
}

/**
 * Append each of `children` to `node`, a text as a text node.
 * @param {Node} node
 * @param {Child[]} children
 */
function append(node, children) {
  for (const child of children) {
    if (Array.isArray(child)) append(node, child);
    else if (typeof child === 'string') node.appendChild(document.createTextNode(child));
    else if (child) node.appendChild(child);
  }
}

/**
 * An HTML element.
 * @template {keyof HTMLElementTagNameMap} K
 * @param {K} tag
 * @param {Attributes} [attributes]
 * @param {...Child} children
 * @returns {HTMLElementTagNameMap[K]}
 */
export function h(tag, attributes = {}, ...children) {
  return built(document.createElement(tag), attributes, children);
}

/**
 * An SVG element.
 * @template {keyof SVGElementTagNameMap} K
 * @param {K} tag
 * @param {Attributes} [attributes]
 * @param {...Child} children
 * @returns {SVGElementTagNameMap[K]}
 */
export function svg(tag, attributes = {}, ...children) {
  return built(document.createElementNS('http://www.w3.org/2000/svg', tag), attributes, children);
}

/**
 * The element with `id`, which the shell of `index.html` holds, of the
 * kind `kind` names.
 * @template {HTMLElement} E
 * @param {string} id
 * @param {new () => E} kind
 * @returns {E}
 */
export function byId(id, kind) {
  const found = document.getElementById(id);
  if (!(found instanceof kind)) throw new Error(`index.html holds no ${kind.name} #${id}`);
  return found;
}

/**
 * A chevron, a door into what a row or a tile holds.
 * @returns {SVGSVGElement}
 */
export function chevron() {
  return svg('svg', { class: 'tw', 'aria-hidden': 'true', width: 12, height: 12, viewBox: '0 0 16 16' },
    svg('path', { d: 'M6 3l5 5-5 5', fill: 'none', stroke: 'currentColor', 'stroke-width': 2 }));
}

/**
 * A key cap.
 * @param {string} key
 * @returns {HTMLElement}
 */
export function kbd(key) {
  return h('kbd', {}, key);
}

/**
 * A button that copies `text` and says so on itself.
 * @param {string} label
 * @param {string} text
 * @returns {HTMLButtonElement}
 */
function copyButton(label, text) {
  const button = h('button', { type: 'button', class: 'pcopy' }, label);
  button.addEventListener('click', () => {
    navigator.clipboard.writeText(text).then(
      () => { button.textContent = 'Copied'; },
      () => { button.textContent = 'Not copied: select the text'; },
    );
  });
  return button;
}

/** The characters a name shows as their code: controls, line and paragraph separators, and those Unicode says reorder or hide text. */
const HIDDEN = /[\p{Cc}\p{Zl}\p{Zp}\p{Bidi_Control}\p{Default_Ignorable_Code_Point}]/gu;

/**
 * `name`, a name the code tree or a file gives, with each control and
 * each character that hides or reorders text shown as its code point, so
 * a name reads as it is spelled.
 * @param {string} name
 * @returns {string}
 */
export function visible(name) {
  return name.replace(HIDDEN, (char) => `<U+${char.codePointAt(0)?.toString(16).toUpperCase().padStart(4, '0')}>`);
}

/**
 * A block holding a prompt the command composed, to copy for an agent.
 * @param {string} title
 * @param {string} prompt
 * @returns {HTMLElement}
 */
export function promptBlock(title, prompt) {
  return h('section', { class: 'pblk' },
    h('div', { class: 'pbh' }, h('h2', {}, title), copyButton('Copy', prompt)),
    h('pre', { class: 'prompt' }, prompt));
}
