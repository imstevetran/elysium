/**
 * Elysium Exception — runtime Exception type with stackTrace.
 *
 * Provides:
 *   createException(message) — create an Exception with stack trace
 *   getMessage(ex) — get exception message
 *   getStackTrace(ex) — get exception stack trace
 *   printException(ex) — print exception details
 *
 * When created, the stack trace is captured at the call site.
 */

/**
 * Default stack trace limit (matches Error.stackTraceLimit convention).
 */
let stackTraceLimit = 10;

/**
 * Exception class with message and stackTrace.
 */
class Exception {
  constructor(message, opts) {
    this.message = typeof message === 'string' ? message : String(message);
    this.stackTrace = null;

    // Capture stack trace
    if (typeof Error !== 'undefined' && Error.captureStackTrace) {
      // V8 optimization
      if (opts && opts.stackTraceLimit !== undefined) {
        const prev = Error.stackTraceLimit;
        Error.stackTraceLimit = opts.stackTraceLimit;
        Error.captureStackTrace(this, Exception);
        Error.stackTraceLimit = prev;
      } else {
        Error.captureStackTrace(this, Exception);
      }
    } else {
      // Fallback: create Error and extract stack
      const err = new Error();
      if (err.stack) {
        // Skip the first two frames (constructor + createException)
        const lines = err.stack.split('\n');
        const relevant = lines.slice(2, 2 + (opts && opts.stackTraceLimit ? opts.stackTraceLimit : stackTraceLimit));
        this.stackTrace = relevant.join('\n');
      }
    }
  }

  /**
   * Returns the stack trace as a string.
   */
  getStackTrace() {
    if (this.stackTrace) return this.stackTrace;
    // Try to lazily capture if not already set
    const err = new Error();
    return err.stack || '';
  }

  /**
   * Returns the message.
   */
  getMessage() {
    return this.message;
  }

  /**
   * Print details to console.
   */
  print() {
    console.error(`Exception: ${this.message}`);
    if (this.stackTrace) {
      console.error(`Stack trace:\n${this.stackTrace}`);
    }
  }
}

/**
 * Create an Exception with the given message.
 * @param {string} message
 * @param {object} [opts]
 * @param {number} [opts.stackTraceLimit]
 * @returns {Exception}
 */
function createException(message, opts) {
  return new Exception(message, opts);
}

/**
 * Get the message from an Exception.
 * @param {Exception} ex
 * @returns {string}
 */
function getMessage(ex) {
  if (!ex) return '';
  return ex.message || '';
}

/**
 * Get the stack trace from an Exception.
 * @param {Exception} ex
 * @returns {string}
 */
function getStackTrace(ex) {
  if (!ex) return '';
  return ex.getStackTrace();
}

/**
 * Print Exception details.
 * @param {Exception} ex
 */
function printException(ex) {
  if (!ex) {
    console.error('Exception: nil');
    return;
  }
  ex.print();
}

module.exports = {
  Exception,
  createException,
  getMessage,
  getStackTrace,
  printException,
  stackTraceLimit,
};
