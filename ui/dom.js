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
 * A key cap.
 * @param {string} key
 * @returns {HTMLElement}
 */
export function kbd(key) {
  return h('kbd', {}, key);
}

/**
 * A block holding a prompt the command composed, to copy for an agent:
 * its button says whether the copy took, and the key that presses it
 * where the place gives one.
 * @param {string} title
 * @param {string} prompt
 * @param {string} [key]
 * @returns {HTMLElement}
 */
export function promptBlock(title, prompt, key) {
  return h('section', { class: 'pblk' }, h('div', { class: 'pbh' }, h('h2', {}, title), copyButton(prompt, key)), h('pre', { class: 'prompt' }, prompt));
}

/**
 * The button that copies `text`, saying whether the copy took, with the
 * key that presses it where the place gives one.
 * @param {string} text
 * @param {string} [key]
 * @returns {HTMLElement}
 */
export function copyButton(text, key) {
  const copy = h('button', { type: 'button', class: 'pcopy' }, 'Copy', key === undefined ? null : kbd(key));
  copy.addEventListener('click', () => {
    navigator.clipboard.writeText(text).then(
      () => { copy.textContent = 'Copied'; },
      () => { copy.textContent = 'Not copied: select the text'; },
    );
  });
  return copy;
}
